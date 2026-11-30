Tempo Player - portable version
===============================

No installer needed. Unzip this folder anywhere (a USB stick, Documents, a synced folder)
and run TempoPlayer.exe.

Because of the file called "portable" next to the exe, Tempo keeps everything in a
TempoData folder beside it instead of in your Windows user profile:

  TempoData\data      settings, your local library list, mixes, cover art, logins
  TempoData\cache     downloaded artwork
  TempoData\webview   the built-in browser (Spotify in-app player, SoundCloud sign-in)
  TempoData\Library   default folder for music you import

Good to know
------------
* Logins are encrypted with your Windows account. If you take the folder to another PC
  (or another Windows user), everything else comes with you, but you'll be asked to sign
  in to Spotify and SoundCloud again. That's on purpose: a copied folder can't be used to
  get into your accounts.
* Moving the folder or plugging the stick into a different drive letter is fine: your
  library and mixes are updated to the new location the next time Tempo starts.
* Music you add from folders outside this one (for example C:\Users\you\Music) is read in
  place, so those tracks only play on a PC that has them.
* Invite links (tempo://...) open whichever copy of Tempo ran most recently, so Tempo
  registers itself as the handler for them when it starts. Everything else stays in
  this folder.
* Tempo needs the Microsoft Edge WebView2 Runtime, which comes with Windows 10 and 11.
  If the window stays blank, install it from https://developer.microsoft.com/microsoft-edge/webview2/
* Windows SmartScreen may warn the first time because the app isn't code-signed yet:
  click "More info" then "Run anyway".
* To switch to normal (installed-style) storage, delete the "portable" file. To remove
  Tempo completely, delete this folder.

Only one copy of Tempo runs at a time, so close the installed version before starting
this one.
