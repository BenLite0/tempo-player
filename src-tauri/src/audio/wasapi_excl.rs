//! Windows WASAPI **exclusive mode**: Tempo takes the device, the Windows mixer is bypassed and the
//! file's samples reach the DAC unchanged, at the file's own sample rate and bit depth.
use super::output::{fill, ring, Keep, Output, Shared};
use super::pcm::{encode, Enc};
use super::OutputInfo;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use wasapi::{Direction, SampleType, ShareMode, WaveFormat};

pub struct Handle {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn find_device(name: Option<&str>) -> Result<wasapi::Device, String> {
    if let Some(n) = name {
        let coll = wasapi::DeviceCollection::new(&Direction::Render).map_err(|e| e.to_string())?;
        let count = coll.get_nbr_devices().map_err(|e| e.to_string())?;
        for i in 0..count {
            if let Ok(d) = coll.get_device_at_index(i) {
                if d.get_friendlyname().map(|f| f == n).unwrap_or(false) {
                    return Ok(d);
                }
            }
        }
    }
    wasapi::get_default_device(&Direction::Render).map_err(|e| e.to_string())
}

pub fn open(
    device_name: Option<&str>,
    rate: u32,
    src_ch: usize,
    src_bits: Option<u32>,
    volume: f32,
) -> Result<Output, String> {
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(OutputInfo, usize), String>>();
    let stop = Arc::new(AtomicBool::new(false));
    let name = device_name.map(String::from);
    let stop_t = stop.clone();

    // We don't know the final channel count until the device accepts a format, so the ring buffer
    // and shared state are created inside the thread and handed back.
    let (cfg_tx, cfg_rx) = mpsc::channel::<(rtrb::Producer<f32>, Arc<Shared>, usize)>();

    let join = std::thread::Builder::new()
        .name("wasapi-exclusive".into())
        .spawn(move || {
            let _ = wasapi::initialize_mta();
            let result = (|| -> Result<(), String> {
                let device = find_device(name.as_deref())?;
                let dev_name = device.get_friendlyname().unwrap_or_else(|_| "Output".into());
                let mut client = device.get_iaudioclient().map_err(|e| e.to_string())?;

                let mut channel_opts = vec![src_ch.max(1)];
                if !channel_opts.contains(&2) {
                    channel_opts.push(2);
                }
                let mut fmts: Vec<(usize, usize, SampleType, Enc, &str)> = vec![
                    (32, 24, SampleType::Int, Enc::I32, "24-bit int (32-bit container)"),
                    (24, 24, SampleType::Int, Enc::I24, "24-bit int"),
                    (32, 32, SampleType::Int, Enc::I32, "32-bit int"),
                    (32, 32, SampleType::Float, Enc::F32, "32-bit float"),
                    (16, 16, SampleType::Int, Enc::I16, "16-bit int"),
                ];
                if src_bits.map(|b| b <= 16).unwrap_or(false) {
                    // 16-bit sources: native 16-bit first
                    fmts.rotate_right(1);
                }

                let mut chosen = None;
                'outer: for &ch in &channel_opts {
                    for (store, valid, st, enc, label) in &fmts {
                        let wf = WaveFormat::new(*store, *valid, st, rate as usize, ch, None);
                        if client.is_supported(&wf, &ShareMode::Exclusive).is_ok() {
                            chosen = Some((wf, ch, *enc, *label, *valid));
                            break 'outer;
                        }
                    }
                }
                let (wf, ch, enc, label, valid) =
                    chosen.ok_or_else(|| format!("device doesn't support {rate} Hz in exclusive mode"))?;
                let block_align = wf.get_blockalign() as usize;
                let (_def, min_period) = client.get_periods().map_err(|e| e.to_string())?;
                client
                    .initialize_client(&wf, min_period, &Direction::Render, &ShareMode::Exclusive, false)
                    .map_err(|e| e.to_string())?;
                let event = client.set_get_eventhandle().map_err(|e| e.to_string())?;
                let buf_frames = client.get_bufferframecount().map_err(|e| e.to_string())? as usize;
                let render = client.get_audiorenderclient().map_err(|e| e.to_string())?;

                let shared = Arc::new(Shared::new(ch, volume));
                let (producer, mut consumer, capacity) = ring(rate, ch);
                cfg_tx.send((producer, shared.clone(), capacity)).map_err(|e| e.to_string())?;
                let depth_ok = (valid as u32) >= src_bits.unwrap_or(16) || matches!(enc, Enc::F32);
                let _ = ready_tx.send(Ok((
                    OutputInfo {
                        device: dev_name,
                        sample_rate: rate,
                        channels: ch as u16,
                        format: label.to_string(),
                        mode: "exclusive".into(),
                        resampled: false,
                        bit_perfect: depth_ok && (ch == src_ch || src_ch == 1),
                    },
                    ch,
                )));

                let mut fbuf = vec![0f32; buf_frames * ch];
                let mut bytes = vec![0u8; buf_frames * block_align];
                // Pre-fill one buffer of silence, then run event-driven.
                render.write_to_device(buf_frames, block_align, &bytes, None).map_err(|e| e.to_string())?;
                client.start_stream().map_err(|e| e.to_string())?;
                while !stop_t.load(Ordering::Relaxed) {
                    if event.wait_for_event(1000).is_err() {
                        shared.failed.store(true, Ordering::Relaxed);
                        break;
                    }
                    let frames = client.get_available_space_in_frames().map_err(|e| e.to_string())? as usize;
                    if frames == 0 {
                        continue;
                    }
                    let samples = &mut fbuf[..frames * ch];
                    fill(samples, &mut consumer, &shared);
                    let out = &mut bytes[..frames * block_align];
                    encode(samples, out, enc);
                    if let Err(e) = render.write_to_device(frames, block_align, out, None) {
                        log::error!("wasapi write: {e}");
                        shared.failed.store(true, Ordering::Relaxed);
                        break;
                    }
                }
                let _ = client.stop_stream();
                Ok(())
            })();
            if let Err(e) = result {
                let _ = ready_tx.send(Err(e));
            }
        })
        .map_err(|e| e.to_string())?;

    let handle = Handle { stop, join: Some(join) };
    match ready_rx.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok(Ok((info, ch))) => {
            let (producer, shared, capacity) = cfg_rx.recv().map_err(|e| e.to_string())?;
            Ok(Output { producer, shared, info, rate, channels: ch, capacity, _keep: Keep::Exclusive(handle) })
        }
        Ok(Err(e)) => Err(e),
        Err(_) => Err("timed out opening device".into()),
    }
}
