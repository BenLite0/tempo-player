//! macOS: switch the output device's nominal sample rate to the track's rate before playback, so
//! CoreAudio doesn't resample (the "auto sample-rate switching" audiophile players do).
#![allow(non_upper_case_globals)]
use core_foundation::base::TCFType;
use core_foundation::string::{CFString, CFStringRef};
use coreaudio_sys::{
    kAudioDevicePropertyAvailableNominalSampleRates, kAudioDevicePropertyNominalSampleRate,
    kAudioDevicePropertyStreams, kAudioHardwarePropertyDefaultOutputDevice, kAudioHardwarePropertyDevices,
    kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeOutput,
    kAudioObjectSystemObject, AudioDeviceID, AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID,
    AudioObjectPropertyAddress, AudioObjectSetPropertyData, AudioValueRange,
};
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null;

fn addr(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: 0 }
}

fn data_size(obj: AudioObjectID, a: &AudioObjectPropertyAddress) -> Option<u32> {
    let mut size = 0u32;
    let st = unsafe { AudioObjectGetPropertyDataSize(obj, a, 0, null(), &mut size) };
    (st == 0).then_some(size)
}

fn all_devices() -> Vec<AudioDeviceID> {
    let a = addr(kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal);
    let Some(size) = data_size(kAudioObjectSystemObject, &a) else { return vec![] };
    let mut ids = vec![0 as AudioDeviceID; size as usize / size_of::<AudioDeviceID>()];
    let mut io = size;
    let st = unsafe {
        AudioObjectGetPropertyData(kAudioObjectSystemObject, &a, 0, null(), &mut io, ids.as_mut_ptr() as *mut c_void)
    };
    if st != 0 {
        return vec![];
    }
    ids
}

fn default_output() -> Option<AudioDeviceID> {
    let a = addr(kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal);
    let mut id: AudioDeviceID = 0;
    let mut size = size_of::<AudioDeviceID>() as u32;
    let st = unsafe {
        AudioObjectGetPropertyData(kAudioObjectSystemObject, &a, 0, null(), &mut size, &mut id as *mut _ as *mut c_void)
    };
    (st == 0 && id != 0).then_some(id)
}

fn has_output(id: AudioDeviceID) -> bool {
    let a = addr(kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput);
    data_size(id, &a).map(|s| s > 0).unwrap_or(false)
}

fn name(id: AudioDeviceID) -> Option<String> {
    let a = addr(kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal);
    let mut cf: CFStringRef = std::ptr::null();
    let mut size = size_of::<CFStringRef>() as u32;
    let st = unsafe { AudioObjectGetPropertyData(id, &a, 0, null(), &mut size, &mut cf as *mut _ as *mut c_void) };
    if st != 0 || cf.is_null() {
        return None;
    }
    Some(unsafe { CFString::wrap_under_create_rule(cf) }.to_string())
}

fn nominal_rate(id: AudioDeviceID) -> Option<f64> {
    let a = addr(kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal);
    let mut rate = 0f64;
    let mut size = size_of::<f64>() as u32;
    let st = unsafe { AudioObjectGetPropertyData(id, &a, 0, null(), &mut size, &mut rate as *mut _ as *mut c_void) };
    (st == 0).then_some(rate)
}

fn supports_rate(id: AudioDeviceID, rate: f64) -> bool {
    let a = addr(kAudioDevicePropertyAvailableNominalSampleRates, kAudioObjectPropertyScopeGlobal);
    let Some(size) = data_size(id, &a) else { return false };
    let n = size as usize / size_of::<AudioValueRange>();
    let mut ranges = vec![AudioValueRange { mMinimum: 0.0, mMaximum: 0.0 }; n];
    let mut io = size;
    let st = unsafe { AudioObjectGetPropertyData(id, &a, 0, null(), &mut io, ranges.as_mut_ptr() as *mut c_void) };
    st == 0 && ranges.iter().any(|r| r.mMinimum <= rate && rate <= r.mMaximum)
}

/// Returns true when the device is now running at exactly `rate`.
pub fn set_device_rate(device_name: Option<&str>, rate: u32) -> bool {
    let id = match device_name {
        Some(n) => all_devices().into_iter().find(|&d| has_output(d) && name(d).as_deref() == Some(n)),
        None => default_output(),
    };
    let Some(id) = id else { return false };
    let rate = rate as f64;
    if nominal_rate(id) == Some(rate) {
        return true;
    }
    if !supports_rate(id, rate) {
        log::info!("device doesn't support {rate} Hz; CoreAudio will resample");
        return false;
    }
    let a = addr(kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal);
    let st = unsafe {
        AudioObjectSetPropertyData(id, &a, 0, null(), size_of::<f64>() as u32, &rate as *const _ as *const c_void)
    };
    if st != 0 {
        return false;
    }
    // The change is asynchronous; wait for the hardware to settle.
    for _ in 0..50 {
        if nominal_rate(id) == Some(rate) {
            std::thread::sleep(std::time::Duration::from_millis(50));
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}
