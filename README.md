# NThing UI for Windows

Dot-matrix desktop widgets in one small `.exe`. No Rainmeter, no installer, nothing else to download.
Free and open source under the [MIT licence](LICENSE).

**[Download nthing-ui.exe](https://github.com/zamansheikh/NThing-UI/releases/latest/download/nthing-ui.exe)**
([all releases](https://github.com/zamansheikh/NThing-UI/releases))

![The widgets in dark and light](assets/preview.png)

**Widgets:** clock, date, battery, memory, storage, music, equalizer, weather, photos, calendar with the
next public holiday, and quotes.

## Use

Needs 64-bit Windows 10 (version 1809 or later) or 11. Run `nthing-ui.exe`; the widgets appear on the right
of the desktop.

The first time, Windows may say it "protected your PC". That is because the file is not signed with a paid
certificate. Click **More info**, then **Run anyway**, or build the program yourself as shown below.

- **Move** a widget by dragging it. Its place is remembered.
- **Right-click** a widget, or click the tray icon, for the menu: show or hide widgets, light or dark theme,
  city, photo folder, start with Windows, reset positions, quit.
- **Music** shows and controls whatever is playing: Spotify, a browser, most players.
- **The equalizer** moves with any sound the PC plays. It rests when there is silence, and while other
  windows cover it.
- **Weather and holidays** start once you click the weather widget and choose your city.
- **Photos** shows a new picture every minute from the folder you choose, subfolders included. Click it for
  the next one. OneDrive photos that are only in the cloud are skipped, not downloaded.
- **Quotes** change every hour, or when you click.
- The clock, the first day of the week and the theme follow your Windows settings.

Settings are in `%APPDATA%\NThing-UI\config.json`. To uninstall, turn off "Start with Windows", quit,
and delete the `.exe` and that folder.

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

To stop the internet use, open "City" in the menu, clear the name and press the button.

## Build

| On | Command | Result |
|---|---|---|
| Windows | `cargo build --release` | `target\release\nthing-ui.exe` |
| macOS or Linux, with Docker | `./build-exe.sh` | `dist/nthing-ui.exe` |

## Work on it

Drawing is separate from Windows, so the design and the tests run on any computer:

```sh
cargo test
cargo run --example preview -- preview.png 1.5   # every widget as a picture, at 150% scale
cargo run --example icon                         # redraws assets/app.ico
```

| File | Contents |
|---|---|
| `src/widgets.rs` | What each widget shows, how it looks and what a click does |
| `src/dots.rs`, `src/icons.rs` | The dot-matrix alphabet and pictures |
| `src/text.rs` | Words in the system's fonts, for any language |
| `src/spectrum.rs` | Turning sound into equalizer bars |
| `src/online.rs` | Reading weather, city and holiday replies |
| `src/win/` | Windows only: windows, menu, dialogs, media, sound, photos, downloads |
| `assets/quotes.txt` | The quotes |

To add a widget, add a `Kind` and a `View` in `src/widgets.rs`, and its data in `src/win/`.

To add a quote, find it word for word in a book on [Project Gutenberg](https://www.gutenberg.org) first.
Many famous quotes were never said by the person they are credited to.

## Check on a real PC before a release

Wine cannot show these:

- "Show desktop" (Win+D) leaves the widgets visible.
- Widgets start behind windows that are already open.
- Restarting Explorer from Task Manager brings back the widgets and the tray icon.
- Music shows the song from Spotify and from a browser, and the three buttons work.
- The equalizer moves with music, stops about three seconds after it, and follows a switch to headphones.
  In Task Manager the program uses next to no CPU while the equalizer is still.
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
