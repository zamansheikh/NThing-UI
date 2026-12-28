# Privacy

NThing UI has no accounts, no tracking, no statistics and no ads. Its makers receive nothing from it.

## What leaves your PC

Nothing, until you choose a city for the weather. Searching for a city and having one set are the only
reasons the program goes online:

| Service | What is sent | When | Their privacy information |
|---|---|---|---|
| Open-Meteo (weather and city search) | The city name you search for | When you press Search | [Terms & Privacy](https://open-meteo.com/en/terms) |
| Open-Meteo | The position of the chosen city, to about a kilometre | Every 30 minutes | the same |
| Google Calendar (public holidays) | The country of the chosen city, as part of the address of its holiday calendar | Once a day | [Privacy Policy](https://policies.google.com/privacy) |

As with every internet connection, these services also see your IP address. The program does not use the
location of your PC.

**To stop it:** open **City** in the menu, clear the name and press the button. Hiding both the weather and
the calendar widget stops it too.

## What stays on your PC

- **Settings**, including your city, photo folder and the apps on the taskbar, are in
  `%APPDATA%\NThing-UI\config.json`. Delete that folder to remove them.
- **Wallpapers** are drawn on your PC. While you use one, the location of your own picture is kept in the
  settings, to bring it back.
- **The equalizer** measures the sound on its way to your speakers. It does not use the microphone, and the
  sound is not saved.
- **Photos, song titles, open windows and system information** are only shown, never saved or sent.

## Questions

Please [open an issue](https://github.com/zamansheikh/NThing-UI/issues). If this page ever changes, its
[history](https://github.com/zamansheikh/NThing-UI/commits/main/PRIVACY.md) shows how.
