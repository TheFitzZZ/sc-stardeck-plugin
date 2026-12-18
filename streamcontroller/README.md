# Flight Telemetry Deck for StreamController

Flight Telemetry Deck adds configurable Star Citizen controls and live telemetry to
StreamController on Linux. This project is unofficial and independent. It is neither endorsed
nor supported by Roberts Space Industries or Cloud Imperium Games.

## Build and install

The x86-64 Linux package targets the `com.core447.StreamController` Flatpak, version
`1.5.0-beta.16`. Build from the repository root with Rust 1.95 or later, `protoc`, a native C
compiler and static glibc development files, and Python 3:

```sh
nice -n 10 python3 streamcontroller/build-package.py
```

The build uses `Cargo.lock`, generates the engine assets, and writes
`dist/flight-telemetry-deck-streamcontroller-linux-x86_64.tar.gz`. The archive has normalized
file metadata; builds with the same compiler, dependencies, and inputs produce the same package.
The statically linked engine runs **inside** the Flatpak. It needs no additional Python packages,
Flatpak permission overrides, or host-spawn service.

Quit StreamController before installing. Extract the archive into its plugin directory, then
start StreamController again:

```sh
plugins="$HOME/.var/app/com.core447.StreamController/data/plugins"
mkdir -p "$plugins"
tar -xzf dist/flight-telemetry-deck-streamcontroller-linux-x86_64.tar.gz -C "$plugins"
```

If you set a custom StreamController data location, use its `plugins` subdirectory instead.
Extracting the archive creates a single `com_thefitzzz_flighttelemetrydeck` plugin folder; for
an upgrade, move the old folder out of `plugins` first so obsolete files cannot be loaded.
Make a backup before replacing or removing a plugin referenced by existing pages.

## Set up the game and controls

1. Enable the game's telemetry interface by adding `server.game.telemetry.enabled = 1` to its
   `user.cfg`. For game triggers, also add `server.game.telemetry.trigger.actions.enabled = 1`.
   Restart the game and copy the telemetry passphrase from **Options → Comms, FOIP, VR & Head
   Tracking**. The usual endpoint under Wine/Proton is `127.0.0.1:2942`. The game and Flatpak
   must be able to reach the same local endpoint.
2. In StreamController's plugin settings for **Flight Telemetry Deck**, enter the game telemetry
   passphrase, not your account password, and select **Apply**. The plugin keeps the connection
   settings in memory for this StreamController session and sends the passphrase to the engine
   over a private pipe, not on the command line or in its logs. Re-enter it after restarting
   StreamController. The plugin does not read or modify the Wine prefix or game profile.
3. Add a Flight Telemetry Deck action to a StreamController key or supported dial, then open
   that action's settings to configure it. For a first check, add **Game** and a **Gauge** set
   to `heart_rate`; **Demo mode** in plugin settings works without a game connection.

## What works

- **Keys (14):** Trigger Action, State Toggle, Gauge, Boost, Master Mode, Operator Mode, Quantum
  Drive, Navigation, Mission, Flight Instrument, Pilot, Ship Status, Annunciator, and Game.
  Settings are per action; press and release use the engine's existing game-action and hold
  behavior.
- **Dials (7):** Master Mode, Flight Instruments, Navigation, Game, Mission, Pilot, and Ship.
  Supported hardware shows the dial's instrument image on its strip segment. The adapter sends
  push, release, one step per reported rotation direction, and short/long segment taps.
  StreamController does not expose the original number of ticks for a turn. Strip swipes and
  standalone touchscreen actions are not mapped.
- **Connection:** The shared engine starts with the first active action. It reconnects when the
  local game becomes available, and StreamController restarts a failed engine and restores active
  controls. The Game key shows the telemetry connection; plugin settings show backend status.

StreamController owns pages, control assignments, and hardware. This adapter does not import
or switch Elgato profiles, run the Elgato Property Inspector or its Assistant, or inject
keyboard shortcuts. The original Elgato software path is unchanged. The Linux build uses a
generic status symbol and substitutes the OFL-licensed VT323 font for Audimat Mono.

The installed Flatpak was exercised with isolated settings and a private GTK display. The Rust
mock game covers telemetry and game actions; physical key feel, dial/touch behavior, and a live
Wine/Proton game session still require a hardware check.

Upstream engine and included assets: Copyright Cloud Imperium Games. See the bundled licenses.
