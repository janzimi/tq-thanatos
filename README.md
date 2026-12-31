# Titan Quest — Bot of Thanatos (v1.5.0)

**English** | [Русский](README.ru.md)

Portable Windows GUI utility written in Rust (`eframe`/`egui`) for automatically farming the **Avatar of Thanatos** achievement (500,000 kills) in *Titan Quest Anniversary Edition*.

Single portable `.exe` with no console window, no Python runtime, and no installer. The `_Firewall` character save is embedded directly into the binary at build time (or loaded from a `_Firewall` folder next to the `.exe`).

- **GitHub:** https://github.com/janzimi/tq-thanatos
- **GitVerse (mirror):** https://gitverse.ru/1oblivka/tq-thanatos

---

## Features

- **Bilingual UI (EN / RU):** automatically detects Windows system language (Russian on Russian Windows, English everywhere else) with an instant `RU` / `EN` toggle in the top bar and an `Auto / Русский / English` selector in Settings.
- **Route Library & Sharing (`routes\*.json`):** save routes with metadata (Act/DLC, Rebirth Fountain, Location/Cave, Game Speed, Notes) and share them as JSON files or one-click via clipboard (**Share** / **Import**).
- **Smart F9 Recording with Real Timing:** captures the real pause between `F9` presses so tight turns and long sprints replay naturally; optionally switchable to a fixed step delay.
- **Mod / Custom Quest Support:** 2 optional extra menu clicks (`Mod / extra click 1` and `2`) with individual pre-click delays (`0–30 s`), configurable click order, and a dedicated exit-to-menu wait (`5 s` default) for overnight stability.
- **Two Farming Modes:** wait at infinite-spawner spots (`1–60 min`) or run fast loop clears (`0 min` = exit to menu immediately after finishing the route).
- **Built-in `_Firewall` Installer & Diagnostics:** one-click save installation with automatic backups (`SaveData\_Backups`), 1080p/1440p/4K coordinate auto-scaling, auto-pause when Titan Quest loses focus, single-pass **Test from Fountain**, and one-click log copy/open.

---

## Built-in Verified Routes

Tested on a 4K display (`3840x2160`, Borderless Windowed) across long unattended runs:

| Route | Act | Mode | Spot Wait | Verified Result |
| :--- | :--- | :--- | ---: | :--- |
| **Giza: Sphinx — Towers (12 steps)** | Act II — Egypt | Vanilla (no mods) | 15 min | 20 & 21 consecutive runs, 0 errors (~20,000 kills in 11h) |
| **Parnassus — Mod Route (21 steps)** | Act I — Greece | Mod (+2 menu clicks) | 0 min | 145 consecutive runs in 3h 49m, 0 errors (~94 s/run) |

---

## In-Game Requirements

- **Display Mode:** Borderless Windowed (recommended for 1080p, 1440p, and 4K).
- **HUD Size:** `Normal`.
- **Force Move Key:** `O` (in game keybindings).

---

## Quick Start

1. Close Titan Quest and launch `tq-thanatos-v1.5.0.exe`.
2. *(Optional)* Click **Install `_Firewall`** on the **Start** or **Settings** tab.
3. On the **Route** tab, pick a built-in route, import one from clipboard, or record your own with `F9` (`F10` to finish) and save it to `routes\`.
4. *(Optional, for mods like `xmax`)* Open **Route -> Menu button calibration & mod launch**, enable 1–2 extra clicks, capture their coordinates with `F9`, and set pre-click delays (`2–5 s`).
5. Stand at the fountain and verify the path using **Test from Fountain**, then switch to the character select screen and click **Start Farm** (or press `F6` in-game).

---

## Hotkeys

- `F6` — Start / resume from pause.
- `F8` — Pause / resume.
- `F9` — Record route waypoint or capture menu button in calibration.
- `F10` — Safe stop / finish route recording.

---

## Building from Source (Windows PowerShell)

1. Install the Rust toolchain (`rustup` / `cargo`).
2. Ensure `_Firewall` is in the repository root next to `Cargo.toml` if you want it embedded into the `.exe`.
3. Unblock helper scripts once: `Unblock-File .\scripts\*.ps1`
4. Run lints and build the portable binary:
   - `.\scripts\check.ps1`
   - `.\scripts\build.ps1`
5. The portable executable will be created at `dist\tq-thanatos-v1.5.0.exe`.

---

## Credits & References

- **Original Inspiration & `_Firewall` Save:** inspired by Carnisthor's original script — [Carnisthor/Bot-of-Thanatos](https://github.com/Carnisthor/Bot-of-Thanatos/) and the [100% Achievements Steam Guide](https://steamcommunity.com/sharedfiles/filedetails/?id=3228874229).
- **Testing & Verified Routes:** special thanks to **[Franco](https://steamcommunity.com/id/francowf/)** for long-run testing, mod timing feedback, and verified routes.
- **Mod Guide:** [Steam guide about the mod](https://steamcommunity.com/sharedfiles/filedetails/?id=2816828263).

---

## License

Released under the [MIT License](LICENSE).
