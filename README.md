# NThing UI for Windows

Dot-matrix desktop widgets in one small `.exe`. No Rainmeter, no installer, nothing else to download.
Free and open source under the [MIT licence](LICENSE).

**[Download nthing-ui.exe](https://github.com/zamansheikh/NThing-UI/releases/latest/download/nthing-ui.exe)**
([all releases](https://github.com/zamansheikh/NThing-UI/releases))

![The widgets in dark and light](assets/preview.png)

**Widgets:** clock, date, battery, memory, storage, music, equalizer, weather, photos, calendar with the
next public holiday, and quotes.

**Taskbar (optional):** replaces the one of Windows with round buttons in the same style.

![The taskbar in dark and light](assets/taskbar.png)

**Wallpapers (optional):** eight designs, drawn by the program for the exact size of your screens, in dark
or light to match the widgets.

![The eight wallpapers](assets/wallpapers.png)

## Use

Needs 64-bit Windows 10 (version 1809 or later) or 11. Run `nthing-ui.exe`; the widgets appear on the right
of the desktop.

The first time, Windows may say it "protected your PC". That is because the file is not signed with a paid
certificate. Click **More info**, then **Run anyway**, or build the program yourself as shown below.

- **Move** a widget by dragging it. Its place is remembered.
- **Right-click** a widget, or click the tray icon, for the menu: show or hide widgets, light or dark theme,
  wallpaper, city, photo folder, start with Windows, reset positions, quit.
- **Music** shows and controls whatever is playing: Spotify, a browser, most players.
- **The equalizer** moves with any sound the PC plays. It rests when there is silence, and while other
  windows cover it.
- **Weather and holidays** start once you click the weather widget and choose your city.
- **Photos** shows a new picture every minute from the folder you choose, subfolders included. Click it for
  the next one. OneDrive photos that are only in the cloud are skipped, not downloaded.
- **Quotes** change every hour, or when you click.
- **Wallpaper** stays as it is until you choose one in the menu. **My own** brings yours back. If you had a
  slideshow or Windows Spotlight, turn that on again in the Windows settings.
- The clock, the first day of the week and the theme follow your Windows settings.

### The taskbar

It is off until you choose **NThing taskbar** in the menu. It then takes the place of the Windows taskbar on
your main screen; other screens keep theirs.

- **Click** an app to open it, bring it to the front or put it away. **Middle-click** opens another window.
- **Right-click** an app to keep it on the taskbar, remove it or close it. Right-click anywhere else for the
  menu.
- **Scroll** over the speaker to change the volume; click it to mute.
- **The arrow** shows the Windows taskbar for a moment, for example for the small icons next to its clock.

The Windows taskbar comes back when you turn this off or quit. No Windows setting is changed. While it is
hidden, a second small `nthing-ui.exe` process waits and brings it back if the program ever crashes. Should
it still be missing, start NThing UI again, or restart "Windows Explorer" in Task Manager.

It cannot replace a Windows taskbar that hides itself or stands at the side of the screen.

Settings are in `%APPDATA%\NThing-UI\config.json`. To uninstall, choose **Wallpaper > My own**
and turn off "Start with Windows" in the menu, quit, and delete the `.exe` and that folder.

## Privacy

There are no accounts, no tracking and no ads. The program stays offline until you choose a city. Then it
sends:

| To | What | When |
|---|---|---|
| Open-Meteo | The city name you search for | When you press Search |
| Open-Meteo | The city's position, to about a kilometre | Every 30 minutes |
| Google Calendar | Your city's country, to get its holiday calendar | Once a day |

The equalizer reads the sound on its way to your speakers, never the microphone. Nothing is recorded to
disk or sent anywhere.

To stop the internet use, open "City" in the menu, clear the name and press the button. More in
[PRIVACY.md](PRIVACY.md).

## Build

| On | Command | Result |
|---|---|---|
| Windows | `cargo build --release` | `target\release\nthing-ui.exe` |
| macOS or Linux, with Docker | `./build-exe.sh` | `dist/nthing-ui.exe` |

Building with `build-exe.sh` is repeatable: on the same type of processor, the same code always gives exactly
the same file. So anyone can check a release that GitHub built against the public code, by comparing the
SHA-256 on its page:

```sh
git checkout v0.6.0      # the version to check
./build-exe.sh linux/amd64 && shasum -a 256 dist/nthing-ui.exe
```

To make a release, raise the version in `Cargo.toml`, commit, and push a tag such as `v0.6.0`. GitHub then
tests and builds it and prepares a draft. Try the file from the draft on a real PC before publishing it.

## Work on it

Drawing is separate from Windows, so the design and the tests run on any computer:

```sh
cargo test
cargo run --example preview -- preview.png 1.5   # every widget as a picture, at 150% scale
cargo run --example preview_bar -- bar.png 1.5   # the taskbar
cargo run --release --example preview_wallpaper -- sheet.png   # the wallpapers
cargo run --example icon                         # redraws assets/app.ico
```

| File | Contents |
|---|---|
| `src/widgets.rs` | What each widget shows, how it looks and what a click does |
| `src/bar.rs` | The taskbar: which apps, where, and how it looks |
| `src/wallpaper.rs` | The wallpapers |
| `src/dots.rs`, `src/icons.rs` | The dot-matrix alphabet and pictures |
| `src/text.rs` | Words in the system's fonts, for any language |
| `src/spectrum.rs` | Turning sound into equalizer bars |
| `src/online.rs` | Reading weather, city and holiday replies |
| `src/win/explorer.rs` | Hiding the Windows taskbar and bringing it back |
| `src/win/` | Windows only: windows, menu, dialogs, media, sound, photos, downloads |
| `assets/quotes.txt` | The quotes |

To add a widget, add a `Kind` and a `View` in `src/widgets.rs`, and its data in `src/win/`.

To add a wallpaper, add a `Design` in `src/wallpaper.rs` that says how large each dot is.

To add a quote, find it word for word in a book on [Project Gutenberg](https://www.gutenberg.org) first.
Many famous quotes were never said by the person they are credited to.

To try the taskbar under Wine, build with `--features wine`.

## Check on a real PC before a release

Wine cannot show these:

- "Show desktop" (Win+D) leaves the widgets visible.
- Widgets start behind windows that are already open.
- Restarting Explorer from Task Manager brings back the widgets and the tray icon.
- Music shows the song from Spotify and from a browser, and the three buttons work.
- The equalizer moves with music, stops about three seconds after it, and follows a switch to headphones.
  In Task Manager the program uses next to no CPU while the equalizer is still.
- The taskbar, on Windows 10 and 11:
  - It covers exactly the place of the Windows one, and maximised windows end above it.
  - Icons are right for normal programs and for store apps. Start, search and the clock open.
  - The Start menu does not bring the Windows taskbar back. Films and games are not covered.
  - The Windows taskbar returns after turning ours off, quitting, and "End task" in Task Manager.
  - Restarting Explorer leaves one working taskbar, and so does signing out and in.
- Wallpapers: each of two screens gets one in its own size, **My own** brings every picture back, and
  switching Windows between dark and light redraws them.
- The photo folder window opens in front and accepts typing.
- A laptop shows the right battery level, and "charging" when plugged in.
- Dragging a widget between monitors with different scales redraws it sharply.
- "Start with Windows" works after signing out and in.

## Credits

- Weather and city search: [Open-Meteo](https://open-meteo.com) (CC BY 4.0), free for non-commercial use.
- Holidays: Google's public holiday calendars.
- Quotes: checked against the books on Project Gutenberg.
- Open source libraries in the program: [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

Versions before 0.2.0 were Rainmeter skins. They are no longer maintained.
