# Designing from a tablet

With this feature you draw and edit **from a tablet (iPad, Android, Surface…) while the machine stays connected to the computer**. The tablet installs nothing: it opens Tlaku in its browser, over the local network (Wi-Fi), and works on **the design you have open on the computer**. Use it to sketch with the pen, arrange pieces on the material with your finger or **trace a photo with the camera**, and then review and send the job from the computer as usual.

> **Note:** this is a design aid. **The tablet never controls the machine.** Testing, framing, sending or starting a job is only done on the computer, with its usual checklist ([Sending jobs safely](09-enviar-con-seguridad.md)). It was tried with a browser and a simulated tablet; **it still has to be tried with a real iPad with Apple Pencil, a tablet with an S Pen and a Surface** (see [Known limits](#known-limits)).

## Before you start: what you should know

- **Off by default.** It only turns on when you enable it, in **Help > Design from a Tablet…**. While it is off, no port is open.
- **The connection is encrypted (HTTPS) by default.** Because you cannot get a public certificate for a private address on a local network, Tlaku creates **its own trust certificate** on your computer and you install it **once on each tablet** (see [Encrypted connection (HTTPS)](#encrypted-connection-https)). That certificate **only works for private network addresses** (192.168.x.x, 10.x.x.x…): even if someone got hold of it, it would be useless for faking an internet site.
- **If you would rather not install anything**, untick **Use HTTPS (recommended)** in the dialog. The connection is then **not encrypted**: anyone who can eavesdrop on that Wi-Fi would see the pairing code and your design, and the tablet's browser limits several features (live camera, full screen, pen pressure). **Use it that way only on your home or workshop network, with a password; never on public Wi-Fi.** The dialog warns you with "Unencrypted".
- The pairing code works once and expires after 2 minutes.
- **It only listens on your local network** (never on the internet) and requires the code from the QR: another device on the network cannot get in without it.

## Step by step

1. On the computer, open the design you want to edit and go to **Help > Design from a Tablet…**. With **Use HTTPS (recommended)** ticked, press **Turn on**. You should see "Listening on 192.168.x.x:47803" and, below it, **Step 1** (install the certificate) and **Step 2** (pair).

   If the computer is on several networks (cable, Wi-Fi, VPN), choose in **Network address** the same network the tablet is on. **Automatic** picks the most likely one.
2. Connect the tablet **to the same Wi-Fi network** as the computer.
3. **Step 1, only the first time with each tablet:** install the computer's certificate on the tablet (next section). Once a tablet trusts it and opens a session, the dialog **collapses Step 1** by itself; **Install on another tablet** opens it again.
4. **Step 2:** open the tablet's camera, point it at the QR code and tap the link. The editor opens in the tablet's browser. The page is now **paired**: the computer lists it under **Paired tablets** and, while it edits, says "Connected and editing: …".
5. To pair **another** tablet (or the same one again), press **New code**: the previous one stops working. **Disconnect** removes one tablet; **Turn off** turns the server off and removes all of them.

The tablet edits **the tab that was active on the computer** when it connected. If you open a different design on the computer, reload the page on the tablet.

## Encrypted connection (HTTPS)

### How it works

When you turn the server on with HTTPS, Tlaku creates (once per installation) **its own certificate authority** and its key, which **never leave your computer**. That authority can only sign **private network** addresses. The tablet has to **trust it once**; after that it opens the page with the padlock and no warnings.

**Step 1** of the dialog gives you three things:

- **Open the installer:** a QR code and an address (`http://192.168.x.x:47804/setup`) with a step-by-step guide for the tablet and the certificate download. That port **is only open while Step 1 is showing** and for **10 minutes** at most (the dialog shows the countdown); it closes when you collapse the step, close the dialog or turn the server off.
- **The SHA-256 fingerprint** of the certificate, in rows of eight bytes.
- **Save certificate…**, to save the file (`tlaku-root-xxxxxxxx.cer`) and hand it to the tablet by **AirDrop, cable or cloud**. **That is safer than downloading it over Wi-Fi**, because it never crosses the network.

### iPad (iPadOS 16.4 or later)

1. Scan the Step 1 QR code and open it in **Safari**.
2. Tap **Download profile** and **Allow**.
3. Open **Settings** > **Profile Downloaded** > **Install** (it asks for the iPad passcode; an unsigned-profile warning appears, which is normal because your own computer created it). You have about **8 minutes** from the download.
4. Go to **Settings > General > About > Certificate Trust Settings** and turn on full trust for "Tlaku (…)".

### Android (11 to 15)

1. Download the `.crt` file (it lands in **Downloads**), or receive it from the computer with **Save certificate…**.
2. Open **Settings > Security & privacy > More security & privacy > Encryption & credentials > Install a certificate > CA certificate** and tap **Install anyway**.
3. Pick the file.
4. Check the fingerprint under **User credentials**.

Menu names **vary by manufacturer and version** (Samsung, Xiaomi…); search Settings for "Install a certificate" or "CA certificate". Android requires a **screen lock** (PIN, pattern or password) to install certificates. *(These steps come from each system's documentation and still need testing on real devices.)*

### Compare the fingerprint

Before accepting, **compare the fingerprint**: the one in the computer's dialog must be **identical** to the one the tablet shows (on the iPad, in the profile or certificate details; on Android, under **User credentials**). If it does not match, **do not install it**: someone on the network may have swapped the file. Saving the certificate with **Save certificate…** and sending it by AirDrop or cable avoids that risk.

### Dialog notices

- **"The certificate changed: install the new one on each tablet."** The authority was regenerated (or the saved one was unusable). Every tablet has to install the new one.
- **"A tablet tried to open it and does not trust the certificate yet."** (with its address, when known). That tablet has not done Step 1.
- **"The certificate expires on …"** It shows up when **30 days or fewer** are left. Regenerate it and install it again on your tablets.

### Removing the certificate from a tablet

- **iPad:** **Settings > General > VPN & Device Management >** the Tlaku profile **> Remove Profile**.
- **Android:** **Settings > Security > Encryption & credentials > User credentials >** the Tlaku certificate **> Remove**.

**Disconnecting** a tablet from the dialog only ends its session: **the certificate stays installed** on it. To invalidate it on **all** tablets at once, use **Regenerate trust certificate**: it deletes the certificate and its key, creates a new one, closes all sessions and restarts the server. The old certificates become useless because their key no longer exists, but you should still remove them from your tablets.

### If the computer's IP address changes

The certificate and the installed app are tied to the address (`https://192.168.x.x:47803`). If the router gives the computer **a different IP**, the installed app stops opening and the tablet says it cannot find the computer. The simplest fix is a **fixed IP** for the computer or a **DHCP reservation** on the router. If it has already changed, open Tlaku again from the dialog's **QR code** (in a browser tab it keeps working); you do not need to repeat Step 1.

### The installable app and the diagnostic page

With HTTPS, the tablet's browser offers to **install Tlaku on the home screen** (iPad: **Share > Add to Home Screen**; Android: **Install app**). It then opens **full screen**, and HTTPS also enables the **live camera** for tracing, keeping the **screen from sleeping** while you draw and more pen data.

If any of that does not work on your tablet, open **`/diag.html`** at the server address (for example `https://192.168.1.20:47803/diag.html`). The **diagnostic page** tells you whether the connection is secure, whether the service worker is active, what pointer type and pressure the pen reports and whether the WebSocket is encrypted (`wss`). Copy what it shows when you ask for help.

## What you see and how to use it

- **At the bottom, within thumb reach:** **Undo** and **Redo** (always visible), and the basic tools: **Select**, **Freehand**, **Shapes** (rectangle, ellipse, polygon, star and line), **Text** and **Pan**. At the end is **Trace a photo**.
- **The pen draws and selects; the finger pans and zooms.** With Freehand, one finger pans the view so a resting hand leaves no strokes; with the other tools, a finger acts like a mouse. Two fingers pan and zoom at the same time. If you rest your palm while the pen is over the screen, the touch is ignored.
- **Floating bar next to the selection:** **Duplicate**, **Rotate 90°**, **Center on bed**, **Snapping** and **Delete**. It appears **below** the selected object (or above, or beside it if there is no room) so it does not cover it, and it hides while you drag.
- **Large fields in millimeters** above the bottom bar: the selection's **X**, **Y**, **Width** and **Height**, with the tablet's numeric keyboard and a lock to **keep the proportions**. Type the number and tap outside the field (or "Done").
- **Long press** on the canvas: opens the same context menu as the computer (group, order, align, flip, duplicate…), without the options that would touch files.
- With **a text selected**, a sheet appears at the top to type it with the tablet's keyboard and change its size. Variables, codes and SHX fonts are not on the tablet.
- Every control on the tablet is **at least 44 px** so it can be tapped with a finger.

The page uses the tablet browser's language (Spanish or English).

## What happens on the computer

- **Every gesture is drawn instantly on the tablet** and sent to the computer **when the pen or finger lifts** (after a short pause). At the top of the tablet you see whether it is "Up to date with the computer".
- **One batch, one history step.** On the computer, what the tablet sends becomes one **History** entry labeled "From tablet: …". **Undo on the computer removes the whole batch** of that entry, not a single stroke.
- **One editor at a time.** If another tablet is already editing, the second one sees "Another tablet is editing right now" and cannot join until the first finishes or you disconnect it. If a tablet loses Wi-Fi, its place is **reserved for about 30 seconds** so it can reconnect.
- **Conflicts.** If you change the design on the computer **while the tablet is also changing it**, the tablet's change is rejected: the tablet reloads the computer's design, tells you, and whatever it had drawn but not yet sent is lost (do it again). Nothing is overwritten blindly. If the tab is **closed** on the computer or a **job is running** from it, the tablet cannot change it and says so.
- **Offline, the editor keeps working.** If the network drops you can keep drawing; on reconnecting, the tablet asks for the design again: if the computer did not change, it sends what was pending; if it did, it reloads and tells you. After several attempts it gives up and offers **Retry**.
- **Images linked from disk** look like a placeholder on the tablet (the tablet cannot read files on the computer), but they **stay intact** in the design.

## What you can NOT do from the tablet (and why)

The tablet only does **editing calculations**: geometry or text goes in and geometry or text comes out. It **cannot:**

- **Connect to, move, frame, test, start or send anything to the machine.**
- **Open, import, save or export files**, or read or write folders on the computer; nor use the materials library, preferences, the queue or the job history.

**Why:** any device on the local network that got hold of a session (especially in the unencrypted mode) could move a laser if that were possible. That is why **the computer's server rejects those commands** (it does not just hide them on screen): anything outside a closed list of design commands gets a "not allowed" error without running anything, and an automatic test checks that against every command in the app. For those things, use the computer.

## Tracing a photo with the camera

1. Tap **Trace a photo** in the bottom bar. The tablet opens its camera (or the photo picker). It works best with **dark strokes on white paper**, good light and the sheet lying flat.
2. When you pick the photo, the **Trace a photo** sheet opens with a preview and two controls: **Threshold** (how dark something must be to count as a stroke) and **Detail** (1 to 5; more detail keeps smaller specks). The other trace settings are the usual ones.
3. Press **Trace**. You will see "Preparing the photo…" and "Tracing on the computer…". **If the photo is larger than 4000 px on a side or heavier than 12 MiB, the tablet scales it down** before sending it (the sheet tells you).
4. The result enters the design **centered on the bed at 80% of its size**, selected, so you can move it or change its size with the mm fields. It is **one history step**: undo removes it. If no strokes are found, try another **Threshold** or more **Detail**; **Another photo** lets you pick a different one.

The photo travels to the computer **as bytes** and is vectorized in memory: **it is not saved on the computer's disk** and not sent to any internet service.

## Layers, parts and codes from the tablet

Tap **More** in the bottom bar: **Measure** (a tool; see "Precision"), **Layers**, **Parts**, **Code**, **Scripts** and **Settings** unfold. Layers, Parts, Code, Scripts and Settings each open a sheet over the canvas (with an **X** to close it). Everything you do there is an ordinary design change: it travels to the computer like a stroke and **undo** removes it.

- **Layers.** Pick the layer by tapping its name (on opening, the one for your selection is shown). If the selection is on another layer, the **Move the selection to "…"** button moves it to the chosen layer. With the large fields you change the **speed** (mm/min; on a galvo machine, mm/s), the **power** (0 to 100%) and the **passes**; with the three buttons, the **mode** (line to cut, fill to engrave, image); and with the last button, whether the layer is **shown on the canvas**. An out-of-range value is clamped for you. Each changed field is **one history step**. The material library is not here: it lives on the computer's disk.
- **Parts.** Pick a generator (box, hinge, gears…), adjust its measurements with the large fields (they start at the factory values; **Factory values** restores them) and tap **Insert**. The sheet shows a preview and the size; the parts land on the bed in a free spot, on the active cut layer (labels go to a new low-power layer) and are **one history step**.
- **Code.** Pick the type (QR, Data Matrix and the barcodes), type the content and set the size and margin. The computer calculates the code and you see it in the sheet; **Insert** places it at the center of what you see, on the active layer. There are no variables or file columns, and no human-readable text under the bars either (it needs fonts from the computer's disk).

## Precision: recognizing shapes, measuring and scaling

- **Hold to recognize.** With **Freehand**, draw a circle, a rectangle or a line (even a wobbly one) and **keep the pen still for half a second** without lifting it. The ink is replaced by the clean shape: a **circle** or an **ellipse**, a **rectangle** (rotated, or straightened if it was nearly square), a **line** or a **polygon** with 3 to 8 sides. Without lifting, **move the pen**: on circles, ellipses, rectangles and polygons you resize from the center; on a line you move the nearest end. When you **lift**, the shape is created. Circle, ellipse and rectangle become shapes with editable fields (**Width**, **Height**, rotation…); the line and the polygon become paths. It is **one undo step** ("Recognized shape: circle", and so on). If the stroke looks like nothing, the ink stays and, on release, you get the usual fitted stroke. You can turn it off in **More → Settings**.
- **Measure.** In **More** tap **Measure** and drag between two points: you see the distance, the angle and Δx/Δy in millimeters. Tapping a shape shows its size, perimeter and area. The measurement stays until you change tools.
- **Scale to a real measurement.** With a measurement made, tap the large **Scale to…** button in the measure panel and type the **real length** in mm on the numeric keypad (for example, a ruler that appeared in a photo). The **selection** is scaled, or **the whole design** if nothing is selected, by the factor real ÷ measured, **from the center** of what is scaled. It is **one undo step**, and the measure line is adjusted so it reads the real value. **Locked** objects are not scaled.
- **Scripts.** **More → Scripts** opens a sheet with the **three examples** that come with Tlaku, the scripts **saved on this tablet** and **Open file** (a `.tlakuscript`). Opening a file **only loads its text**: nothing is read or run until you tap **Read parameters** (and nothing creates shapes until **Preview**). The code is shown **read only** so you can review it; to change it, use the computer. Adjust the **parameters** with the form (large touch fields) and tap **Preview**: the computer runs the script and the sheet shows the design **Now** and the **Proposal** side by side. **Apply** makes it **one history step** ("Script: name"; **Undo** removes it in one go); **Discard** changes nothing. **Save on this device** keeps the script in the tablet's browser (up to 20 scripts of 64 KiB; it does not travel to the computer) and **Delete** removes it (it asks for a second tap). Only **one script runs at a time** across the whole app: if the computer has one running, the tablet tells you. A script never starts or moves the machine.
- **Settings.** **More → Settings** opens a sheet with large checkboxes: **Finger draws too**, **Recognize shapes on hold**, **Straighten strokes to 0, 45 and 90°**, **Magnetic snapping**, **Snap to the grid** and **Left-handed bar** (moves **Undo** and **Redo** to the right side). The settings are **saved in the tablet's browser**: they do not travel to the computer or change the computer's own.

## Common problems

| Symptom | What to do |
|---|---|
| **The tablet cannot open the QR address** ("cannot connect", keeps loading). | Almost always **client isolation** on the Wi-Fi: some guest networks, routers or access points stop devices from seeing each other. Connect the tablet and the computer to the **main network** (not the guest one) or one without isolation. Check that both are on the same network. |
| The tablet and computer are on the same network but it **does not connect**. | Check the computer's **firewall**: on macOS accept "allow incoming connections" for Tlaku; on Windows let Tlaku use **private networks** in the Firewall prompt; on Linux open the port the dialog shows (47803 by default). If the computer uses a **VPN** or several networks, pick the right **Network address**. |
| "**Another tablet is editing right now**". | Only one edits at a time. Wait for it to finish or press **Disconnect** in the computer's dialog. |
| "**This tablet is not paired**" or "**The code expired**". | The code works **once** and lasts **2 minutes**. Press **New code** on the computer and scan again. A session with no activity expires after 12 hours. |
| "**The computer ended this session**". | Someone pressed **Disconnect**, turned the server off or changed the network address. Scan the QR again. |
| "**The connection with the computer was lost**". | Check both devices' Wi-Fi. The editor keeps working and reconnects by itself; if it gives up, tap **Retry**. |
| "**The computer changed the design in the meantime**". | That was a conflict: the tablet reloaded. Do your last change again. |
| The tablet shows the page but **the pen is not pressure-sensitive**. | Without HTTPS the browser does not hand over all the pen data. Use HTTPS (see [Encrypted connection](#encrypted-connection-https)) and open `/diag.html` to see what data your pen reports. |
| The browser warns that **the connection is not private**, or the tablet **will not open the `https://` address**. | The tablet does not trust the certificate yet: do **Step 1** (the dialog warns "A tablet tried to open it and does not trust"). If you already did and the certificate changed (regenerated), install the new one. |
| The installed app **says it cannot find the computer**. | The computer's IP changed. Open Tlaku again from the QR code and, so it does not happen again, give it a fixed IP or a router reservation. |

## Viewing the cut preview (look only)

1. Tap **Preview** in the **header** (top right). A screen opens with the **cut and engrave** toolpath over your machine's bed, calculated on the computer.
2. **One finger pans, two fingers zoom** (there are also **+**, **−** and **Fit the bed** buttons). The **Toolpath progress** slider shows how far the laser would get and how much time would have passed.
3. On the side you see the **estimated time**, the distances and times for cutting, engraving and rapid moves, the **layer order** (with a button to highlight each one in the drawing) and the engine's notes. **Show rapid moves** and **Show overscan** choose what is drawn.
4. **Linked images are not part of the calculation** (the tablet does not have the computer's files): a notice says how many were left out. To see them, use the computer's preview. The path always starts from the absolute origin, not from wherever the head is.
5. If the design changes while the screen is open, a notice offers **Refresh**. **Back to the design** closes it.

It is **view only**: there is no button to start, frame or send. The computer gives the tablet the machine profile **without the port, network address, macros or saved positions**.

## Known limits

- **Unencrypted** (if you untick HTTPS): use it only on trusted networks. With HTTPS you have to **install the certificate once on each tablet**, and the iPad and Android menu names may vary.
- **Real tablets and pens still need testing** (iPad with Apple Pencil, Samsung tablet with S Pen, Surface): so far it was tried with a browser at tablet size. No simulator gives pressure or hover.
- **One tab per connection** (the one active on the computer) and **one editor at a time**; several tablets editing at once is not planned for now.
- Disk images show as a placeholder, and the tablet's bar has no node editing, no warp and no boolean operations (several options do come up with the long press).

---

Next: [Preview and cut order](07-vista-previa.md)
