# Privacy and the data Tlaku sends

The official Tlaku installers send **anonymous usage and error data** so the project can decide what to improve: what is used, with which machines and what fails. **Never your designs or your files.** This chapter says exactly what is sent, what never is, how long it is kept and how to see it. The same information is on the [public privacy page](https://jahziel1.github.io/tlaku/en/privacy/).

> **There is no switch in the application.** Tlaku is free software: anyone who does not want to send anything builds the program from the source and that build sends nothing (see [Building without telemetry](#building-without-telemetry)).

## In short

- It is **counts and codes** from a closed list. Nothing from your work.
- **There is no account and no identifier that follows you**: each launch carries a random number and each day another one, discarded at midnight.
- **The server does not store your IP address.**
- Errors are kept for 180 days and usage counts for 3 months.
- You can see the next batch, exactly as it would go out, in **Help > What data Tlaku sends…** (see [How to see it in the app](#how-to-see-it-in-the-app)).

## What is sent

A batch is a small JSON document (64 KiB and 200 events at most). The server **rejects any field that is not on the list** and any text containing paths.

**Installation data, in every batch:**

| Field | What it is |
|---|---|
| Version | The Tlaku version. |
| System | Windows, macOS or Linux, and the system's major number (on Linux, the kernel's). |
| Processor | Only the type (`x86_64` or `aarch64`). |
| Language | The language of Tlaku's interface, not the system's. |
| How it was installed | The installer type (`dmg`, `msi`, `nsis`, `appimage`, `deb`, `rpm`, `flatpak` or `other`). |
| Mode | Whether the interface was in simple or full mode. |
| Identifiers | Two random numbers: one per launch and one per day. |

**Events:**

| Event | What it carries |
|---|---|
| Session start | Only that Tlaku was opened. |
| Feature use | The internal name of a command (for example, the one that draws a rectangle) and how many times it was used in the session. Not the order or the time. |
| Machine | The controller type (GRBL, Ruida, K40, galvo…), the firmware it reports about itself (only for GRBL- or Marlin-type controllers; for Ruida, K40 and galvo it is left empty because its text carries board or USB numbers), the work area rounded to 50 mm, and whether the connection worked or which code it failed with. **Virtual machines are not recorded.** |
| Job | The controller type, the kind of job (cut, engrave, mixed or galvo), how it ended (finished, cancelled, error, alarm or interrupted) and, as **ranges**, the duration ("5 to 15 minutes") and the number of layers ("2 to 3"). Never exact values. |
| Error | A stable code (such as `gcode_zero_power`) and the place where it happened (a command or a module). **Never the text of the message**, because it can carry paths or names: an error without a code goes out as `uncoded`. |
| Unexpected close | If Tlaku closes because of a failure: whether it was in the engine or the interface, and the module and line **of our own code** (such as `tlaku_raster::scan:196`). No message and no paths. |

## What is never sent

- Your designs, previews or the G-code.
- File names or paths.
- Text, layer, material or profile names that you wrote.
- Serial ports, IP addresses or names from your local network.
- Serial numbers.
- Your computer or user name.
- Your location.
- The exact time of each action: the server puts the date on the batch.
- Error messages: only their code.

The server also **does not store the IP address** of whoever sends a batch.

## No fixed identifier

Tlaku has **no installation identifier** that lasts from one day to the next. It uses two random numbers:

- **Session:** new on every launch; it only lives in memory.
- **Day:** new each day (by local date); it is kept in a small file only so it can be reused that same day and is replaced when the date changes.

This lets active installs be counted per day without following anyone from one day to the next.

## When it is sent

- **When Tlaku opens** (whatever was pending) **15 minutes after it opens** (so someone who tries it only once is counted too) and then **every 4 hours of use**, in the background.
- **Never while a job is running** on the machine: it waits until it finishes.
- **Closing does not wait for the network:** the batch in progress is saved to disk and goes out at the next launch, so closing Tlaku is never delayed.
- Without internet, or with the server down, the batch waits in a queue on disk (20 batches or 512 KiB at most; the oldest are dropped) and is retried at the next launch.
- The tablet ([Designing from a tablet](06c-disenar-desde-tablet.md)) and the [MCP server](06b-servidor-mcp.md) send nothing.

## Where it is stored and for how long

| What | Where | How long |
|---|---|---|
| Usage counts | Cloudflare Analytics Engine | 3 months |
| Errors and unexpected closes, grouped by day with a counter | Cloudflare D1 | 180 days |

It is the project's own server (Cloudflare Workers), with no third-party analytics SDKs or services.

## How to see it in the app

- **The first-launch card.** The first time you open a version that sends data, a discreet card (bottom left of the canvas) says so, with the buttons **See what is sent** and **Got it**. It blocks nothing and asks for no permission, and it only appears if that build really sends data.
- **Help > What data Tlaku sends…** opens a dialog with a short explanation, the **next batch as formatted JSON, exactly as it would go out**, a **Copy** button and the link to the public page. Above the batch it says whether **that build sends data or not**. If the batch is still small, it is because it is built from what happened since the last send.

## Building without telemetry

The switch is a build-time one: the official installers are built with the `TLAKU_TELEMETRY_CONFIG_URL` variable. **Without that variable the module does nothing: no network and no disk.** A build of your own, compiled from the source without that variable, sends nothing and **Help > What data Tlaku sends…** says so. Anyone who distributes Tlaku (a distribution, a Linux package, a fork) can build it that way.

## The code

- The app module: `apps/desktop/src-tauri/src/telemetry/` (builds the batches, stores them and sends them).
- The server and its closed schema: `telemetry/` and `telemetry/schema/v1.json`.
- The design, with the reasons for each decision: `docs/diseno-telemetria.md` (in Spanish).

Next: [Index](00-indice.md)
