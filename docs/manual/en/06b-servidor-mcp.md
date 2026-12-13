# Designing with an AI agent (MCP server)

Tlaku ships an **MCP server**: a small program that lets an AI agent (Claude, Cursor, VS Code with Copilot, Antigravity...) **design laser parts with Tlaku's own engine**. It can draw shapes and text, build finger-joint boxes, trace an image, check whether the design can be cut, look at the result in a picture and save it. You stay in charge: the agent leaves a `.tlaku` file, and **you** open it in Tlaku, review it and send it to the machine.

> **What it is and what it is not.** It is a server that you connect to **your own** AI client. Tlaku has no AI assistant inside the app and never contacts an AI service on its own. What the agent reads from your design (measurements, preview pictures) goes to the model behind the client you chose, so the same privacy rules as that client apply.

> **Status:** first version (file mode). The agent works on **in-memory copies** of documents and saves into the folders you allow; **to let it edit live the project you have open in the app, turn on the [live connection](#live-connection-let-the-agent-work-on-the-design-you-have-open)** (off by default). What is missing is listed in [Known limits](#known-limits).

## Safety: what the server never does

- **It never controls the machine.** There are no tools to jog the head, frame, start, pause, send G-code, open the console, run macros or change preferences. An automated test walks the tool list and fails if anything like that shows up. You send the job yourself from Tlaku, with its usual checklist ([Sending jobs safely](09-enviar-con-seguridad.md)).
- **It only reads and writes inside the folders you allow** with `--allow-dir`. Paths containing `..`, symbolic links that leave those folders and files with extensions a tool does not need are all refused. Without `--allow-dir` the server touches no file at all (it only works on new documents in memory).
- **It runs no code** (no scripts, no shell) and **never creates folders or overwrites files** unless the agent explicitly asks for `overwrite`.
- **Foreign files do not sneak in.** An SVG that links an image by path (`<image href="/path/photo.png">`) does not cause that file to be read: only embedded images count. A `.tlaku` project that points to an image outside the allowed folders cannot be traced or exported.
- **Text that comes from images, SVG files or file names is data, not instructions.** The server's instructions tell the agent so, but the real protection is that there is nothing dangerous to do.
- Every change bumps a `revision`, and the agent can **undo** its last batch (`tlaku_undo`).

Even so, **always review the result before sending it**: an agent can get a measurement or a power setting wrong. Open the `.tlaku` in Tlaku, look at the [preview](07-vista-previa.md), run [Check design](07b-revisar-diseno.md) and start with low power on scrap material.

## Getting it running

1. **Open Tlaku once** and go to **Help > Connect an AI Agent (MCP)…**. The MCP server is **built into the app**: the same program you open also handles `mcp` as a subcommand, without opening a window, so there is nothing to build or install separately. The dialog lets you **pick the working folder** and shows ready-made blocks (with the right path for this install) for **Claude Desktop, Claude Code, Cursor and VS Code**, each with a **Copy** button.
2. **Pick a working folder**, for example `~/Tlaku`. The server reads the designs and images you give it there and saves its work there. You can pass `--allow-dir` several times if you edit the command by hand.
3. **Paste the block into your client** (next sections). The full command is Tlaku's program plus `mcp --allow-dir <folder>`:

```
<Tlaku program> mcp --allow-dir /Users/your-user/Tlaku
```

In the examples below, `/path/to/tlaku` stands for **the path to Tlaku's program on your install**: the dialog fills it in for you. For reference, the typical paths are:

| Install | Program (`command`) |
|---|---|
| macOS (`.dmg`) | `/Applications/Tlaku.app/Contents/MacOS/tlaku-desktop`. **Open the app once** before connecting the client, so macOS (Gatekeeper) has already allowed it to run. |
| Windows (`.exe` installer, per user) | `%LOCALAPPDATA%\Tlaku\tlaku-desktop.exe` (with the `.msi`: `C:\Program Files\Tlaku\tlaku-desktop.exe`). In JSON the backslashes are doubled; the dialog does it for you. |
| Linux, `.deb` package | `/usr/bin/tlaku-desktop` |
| Linux, AppImage | The path of the `.AppImage` file itself (the dialog reads it from the `APPIMAGE` variable; the temporary path it mounts at does not work). |
| Linux, Flatpak | `flatpak run io.github.jahziel1.tlaku mcp --allow-dir ~/Documents/Tlaku` (the command is `flatpak` and the arguments start with `run io.github.jahziel1.tlaku`). The agent only sees what Flatpak lets Tlaku see: **Documents** and **Downloads** (and **Pictures**, read-only), so the working folder must be inside one of them. |

The executable name can differ a little between installers: **trust what the dialog shows**. If you build Tlaku from source you can also use the command-line program: `tlaku mcp --allow-dir …` (`cargo build --release -p tlaku-cli`; it ends up in `target/release/tlaku`); it takes the same options.

Options:

| Option | What it does |
|---|---|
| `--allow-dir <folder>` | A folder the server may read and write. Repeatable. A relative path from the agent is resolved from the first one. |
| `--max-image-px <n>` | Longest side, in pixels, of the pictures the server returns (64 to 4096; default 1024). Larger means more detail but more cost on the client side. |
| `--http [<address>]` | Serve over local HTTP instead of stdio (optional; see "Local HTTP connection"). Only `127.0.0.1` or `::1`; default `127.0.0.1:47900`. |

The server talks over standard input and output (stdio): the client starts it and stops it by itself. It opens no network port (unless you turn on the optional local HTTP connection, below).

### Claude Desktop

Open the configuration file (in Claude Desktop: **Settings > Developer > Edit Config**; on macOS it is `~/Library/Application Support/Claude/claude_desktop_config.json`, on Windows `%APPDATA%\Claude\claude_desktop_config.json`) and add:

```json
{
  "mcpServers": {
    "tlaku": {
      "command": "/path/to/tlaku",
      "args": ["mcp", "--allow-dir", "/Users/your-user/Tlaku"]
    }
  }
}
```

Quit and reopen Claude Desktop. On Windows, double the backslashes (`"C:\\Users\\your-user\\AppData\\Local\\Tlaku\\tlaku-desktop.exe"`).

### Claude Code

```
claude mcp add tlaku -- /path/to/tlaku mcp --allow-dir /Users/your-user/Tlaku
```

By default it is available only in the current project; add `--scope user` to have it everywhere. `claude mcp list` shows whether it connected.

### Cursor

Create or edit `~/.cursor/mcp.json` (all projects) or `.cursor/mcp.json` inside a project:

```json
{
  "mcpServers": {
    "tlaku": {
      "command": "/path/to/tlaku",
      "args": ["mcp", "--allow-dir", "/Users/your-user/Tlaku"]
    }
  }
}
```

### VS Code (GitHub Copilot)

Create `.vscode/mcp.json` in your working folder (or run **MCP: Open User Configuration** to have it in every project). **Note:** here the key is `servers`, not `mcpServers`:

```json
{
  "servers": {
    "tlaku": {
      "type": "stdio",
      "command": "/path/to/tlaku",
      "args": ["mcp", "--allow-dir", "/Users/your-user/Tlaku"]
    }
  }
}
```

Copilot Chat only uses MCP tools in **Agent** mode.

### Antigravity

Antigravity (Google's editor) accepts stdio MCP servers, but **we could not verify its exact format or where its configuration file lives**. The expected shape is the same `mcpServers` block as Claude Desktop and Cursor, edited from the agent panel (**Manage MCP Servers**, then **View raw config**). If your version asks for something different, give it the same facts: `command` = the path to Tlaku's program, `args` = `mcp`, `--allow-dir`, your folder. If you try it, tell us which format it wanted.

### Local HTTP connection (optional)

**stdio is still the recommended way**: it is the simplest and opens no port. Local HTTP is for clients that prefer HTTP, or when you want **several clients at once** talking to the same server (they all see the same open documents). It is **off** by default: it only exists if you ask for it with `--http`.

```
tlaku mcp --http --allow-dir /Users/your-user/Tlaku
```

In the desktop app it is the same subcommand: `/path/to/tlaku mcp --http --allow-dir ...`. With no address it listens on `127.0.0.1:47900`; give another with `--http 127.0.0.1:PORT` (or `--http [::1]:PORT`). On start it prints, **to stderr**, the URL (`http://127.0.0.1:47900/mcp`), the **token** and the commands to set up the client. Press Ctrl+C to stop it.

The token changes on every start. If you would rather set the client up once, fix it yourself with the `TLAKU_MCP_TOKEN` environment variable (at least 32 characters, visible ASCII only, no spaces):

```
TLAKU_MCP_TOKEN="$(openssl rand -hex 32)" tlaku mcp --http --allow-dir /Users/your-user/Tlaku
```

**Claude Code** (with the authorization header; in `--header`, put your own token):

```
claude mcp add --transport http tlaku http://127.0.0.1:47900/mcp --header "Authorization: Bearer YOUR_TOKEN"
```

**VS Code** (`.vscode/mcp.json`; the token is asked once and is not written in the file):

```json
{
  "inputs": [
    { "type": "promptString", "id": "tlaku-token", "description": "Tlaku MCP token", "password": true }
  ],
  "servers": {
    "tlaku": {
      "type": "http",
      "url": "http://127.0.0.1:47900/mcp",
      "headers": { "Authorization": "Bearer ${input:tlaku-token}" }
    }
  }
}
```

**Cursor** (`~/.cursor/mcp.json`):

```json
{
  "mcpServers": {
    "tlaku": {
      "url": "http://127.0.0.1:47900/mcp",
      "headers": { "Authorization": "Bearer YOUR_TOKEN" }
    }
  }
}
```

These formats follow each client's documentation; we have not tried them on every version. If yours asks for a different shape, give it the same facts: the URL and the `Authorization: Bearer <token>` header.

**Security:**

- **This computer only.** The server refuses at start any address other than `127.0.0.1` or `::1`; there is no option to open it to the network. It also checks `Host` and `Origin` (a 403 if they are not local), so a web page cannot use it from your browser. It sends no CORS headers.
- **The token is the key.** Every request without the right token gets a 401. Anyone who has it and is on this computer can design in the folders you allowed, so **do not share it**, do not paste it in chats and do not commit it to a repository (that is why VS Code asks for it separately). If you think it leaked, stop the server and start it again (or change `TLAKU_MCP_TOKEN`).
- The **same allowed folders** (`--allow-dir`) and the same tools as over stdio, with no machine tools at all. Open documents are shared among the clients connected to the same server.
- Requests can be up to 32 MiB.

## Live connection: let the agent work on the design you have open

By default the agent works in **file mode**: on in-memory copies and files in its own folder. With the **live connection** it can also **see and edit the design you have open in the Tlaku window**, without going through loose files.

**How to turn it on.** Help > **Connect an AI agent (MCP)…** and check **Let an AI agent edit the design I have open**. It is off by default; while it is off, Tlaku opens no local connection at all. A preferences package (`.tlakuprefs`) from someone else never turns it on. Turning it off cuts the agent's connection immediately.

**What the agent can do.**

- See the open tabs and read the design in any of them.
- **Replace the design of a tab** with a new version. Each batch of changes shows up in the history as **a single step** ("Agent: …") and Tlaku tells you with a discreet message.
- Open a file (a `.tlaku` or an importable design) in a new tab, through the app's normal flow and without dialogs.
- Bring the Tlaku window to the front.

**What it can never do.** Connect to, move or send anything to the machine, start, pause or stop jobs, or touch your preferences: those operations **do not exist** in the live connection and the server rejects them even if the agent asked. It also cannot change the tab a running job was launched from: if it tries, it gets an error and the design is left alone.

**Undo.** If you do not like something, **Undo** (Cmd/Ctrl+Z) removes the agent's whole batch at once, and **Redo** puts it back. In the History panel they appear labelled "Agent: …".

**If you change something while the agent is working.** Each tab keeps a change counter. If you edit, undo or open another document while the agent is preparing its proposal, its change is rejected as a **conflict** instead of overwriting yours: the agent reads the design again and redoes its proposal.

**Limits of the live connection.** One agent at a time, only from this same computer (the connection is a local socket, not the network) and only with the main window (extra windows do not have it). Tlaku must be open. If another copy of Tlaku is already using the connection, this one does not start and the dialog says so. What the agent sees of the design is, in effect, sent to the model of the client you chose: the same privacy rule as above applies.

**Opening `.tlaku` files with Tlaku.** From this version on, double-clicking a `.tlaku` (or "Open with" Tlaku) opens it in a new tab of the window you already have open, instead of starting a second copy of the app.

## The tools

The agent sees these 23 tools (all prefixed `tlaku_`). Those that return data give it both as text and as structured data.

| Group | Tool | What it does |
|---|---|---|
| Document | `open_document` | Opens a `.tlaku` or imports an `.svg`, `.dxf`, `.pdf`, `.ai` or `.lbrn` from an allowed folder, or creates an empty document (a cut layer and an engrave layer) with a bed size. Returns the `doc_id` the other tools take. |
| | `doc_info` | Summary: bed, layers with their mode, object count, `revision`. |
| | `save_as` | Saves the document as a `.tlaku` in an allowed folder. It also writes the bed and the sheets left by `arrange` (optional `layout` field of the file, the format version does not change): reopening without `bed_mm` uses the saved bed (if `bed_mm` is passed, the argument wins) and the sheets come back on their own for `check_design`. |
| | `export` | Exports to SVG, DXF, PDF or PNG (the whole document or some ids). |
| | `undo` | Reverts the agent's last batch. |
| Look | `list_objects`, `get_object` | A paged, filterable list of objects (`sort`: `area`, `size` or natural `id`, plus `limit`, gives "the 10 biggest pieces"; each object carries its area in mm²), and the detail of one: box, contours, nodes, simplified geometry. |
| | `render_view` | A small PNG of the design or a region, each layer in its own color, with a grid. Raster images are drawn too, under the vectors, with the dithering their layer would engrave (`dither_preview`, on by default); `layers` shows only some layers. |
| Edit | `apply_ops` | One **atomic** batch of operations (all or nothing): `add_shape` (rectangle, rounded, circle, ellipse, polygon, SVG path), `add_text`, `import_svg`, `transform` (move, scale, rotate, mirror, fit into a rectangle), `boolean` (union, difference, intersection, xor), `offset`, `close`, `delete`, `duplicate`, `set_layer`, `rename`, `group`, `ungroup`, `flatten` (painting order), and, to clean up a path, `simplify`, `remove_small`, `bridges` and `split` (see below). Supports `dry_run` and `base_revision`. |
| | `arrange` | **Nests** pieces on a sheet with the same engine as the app's Arrange tool. Each object (or whole group) is one piece and may rotate (`allow_rotation`: none, quarter turns, grain only, stepped or free); it stays `spacing_mm` away from the others. Closed shapes only. What does not fit stays where it was and is listed in `unplaced_ids`; `max_sheets` allows more sheets (to the right of the first, 20 mm apart), `copies` places N copies of each piece (new objects) and `ids` chooses what to arrange. It returns how many fit, the sheets used, utilization in % and the new box, as **one undo step**. Supports `sheet_mm` (default: the bed), `dry_run` and `base_revision`. It does not avoid objects it is not arranging: pass `ids` or arrange everything. If the search time runs out while allowed sheets are still free, the remaining ones are filled with a single quick pass: a piece that fits an empty sheet is never left out for lack of time. **Stacked layers:** `per_sheet: "group"` puts each top-level group (or loose object) on its own sheet and moves the whole set as **one block**: the box of all of them together goes to the corner (`margin_mm`) of every sheet with the same rotation, so the cut sheets line up when stacked (`copies` does not apply; if the block does not fit it says so and changes nothing). `per_sheet: "layer"` does the same with **one sheet per document layer** (colour layer; a group that spans layers goes with the layer of its first object). To keep every piece's orientation use `allow_rotation: "none"`. With the default `per_sheet` (`nest`), when the document has 2 or more layers that look stacked (of similar size, or one over another like a foreground inside the sky frame) and a sheet receives pieces of several layers, the reply carries a warning suggesting `per_sheet`. |
| | `set_layer` | Name, mode (line, fill, image), speed in mm/min, power in % and passes of a layer, and for `image` layers the engraving settings of photos (see below). A design setting; nothing is sent to any machine. |
| | `list_part_generators`, `generate_part` | The [part generators](03g-generadores-de-piezas.md) (finger-joint boxes, hinges...) with their parameters. |
| | `list_fonts` | The fonts available to `add_text`. |
| Image | `trace_image` | Traces a bitmap into vectors at a real size in mm, as a single undo step (see below). |
| | `import_image` | Places an image as a raster object to engrave, with its size and position; `crop_px` keeps one rectangle of the photo. |
| | `import_design` | Puts a vector file (SVG, DXF, PDF, AI, LBRN) into a document that is **already open**, as one undo step (see below). |
| | `inspect_image` | What is this image and how to use it: threshold, colors, silhouette / line art / photo (see below). |
| | `segment_image` | Splits an image into color regions (for layered art, such as a landscape by depth) and writes masks to trace (see below). |
| Quality | `check_design` | Can it be cut? (see below). |
| | `compare_with_reference` | IoU and differences by region against the reference image (see below). |
| | `measure` | Boxes, areas, perimeters, distances and estimated time. |
| Live | `app_status`, `open_in_app` | Only with the app open and the live connection on: see [The live agent](#the-live-agent-working-on-the-open-tab). `open_document` also takes `app: true`. |

Everything is in **millimeters**, with the origin at the **bottom-left** and Y pointing up; rotations are counter-clockwise.

### `trace_image`: from an image to vectors

It takes a `png`, `jpg`, `jpeg` or `bmp` file from an allowed folder, or the id of an image object already in the document. The agent gives the **size of the shape itself** (`width_mm` **or** `height_mm`: the box of everything traced, not counting the white margins of the picture; the other follows the proportions), where to put it (`at`, the bottom-left corner of that box), the layer, and the trace settings: threshold, invert, blur, minimum speck size, corner angle, smoothness, curves or straight segments, and a region in pixels. It returns the ids created, how many shapes, contours and nodes came out, the box in mm and a **small picture with the trace in red over the original**, so the agent (and you) can see how well it went. It handles silhouettes and logos well; geometric parts (circles, rectangles, text) are better **rebuilt** with shapes and text, which come out cleaner. A photo is not traced: place it with `import_image` to engrave it.

An image over 8192 px per side or 16 megapixels (a 24 MP photo, say) is **shrunk** keeping its proportions instead of being refused, and the reply says so (`traced_px` gives the size it was traced at). `region_px` still counts pixels of the original file. `inspect_image` and `compare_with_reference` do the same. Only an image over 20,000 px per side or 100 megapixels is refused.

**The size is the shape's.** `width_mm` or `height_mm` measure the box of what was traced, and the other side follows the exact pixel proportions of the traced area: a 1920 × 1446 px photo at `width_mm: 200` is 150.625 mm tall (not 150, because it is not 4:3). For another proportion, crop with `region_px`. If the shape does not fill the image (a light border, for example), the reply text gives the box of the shape and that of the whole area (`size_mm`) and suggests `image_frame_mm {x, y, width}`, which fixes mm per pixel so the **whole** area measures exactly that width.

**By tones and regions.** With `levels` (increasing thresholds, for example `[0.33, 0.66]`) instead of `threshold`, the trace gives **one band per tone**, dark to light, each in its own layer (`layers`, or new "Tone N" layers), all with the same size and position, so they either fit without overlapping (`stack: "bands"`, the default: multi-tone stencils, layered wood) or stack up (`stack: "cumulative"`: each layer also holds the darker ones). The lightest band is left out (`skip_lightest`; it is usually the background). The reply gives, per band, its layer, group, object count, area and box. `region_polygon_px` (points in pixels of the original file) traces only what falls inside a polygon, handy when neighboring figures touch. With more than 20 objects the reply lists only the first 20 ids (`created_more` says how many are missing) and gives the **group** to use as `ids: ["<group>"]`.

**Aligned traces.** With `image_frame_mm: {x, y, width}` (bottom-left corner and width in mm of the **whole** image, not of the region) every traced shape lands in mm exactly where it is in the image, at the same mm/px scale in every call (`mm_per_px` in the reply): regions, thresholds, `levels`, stencil and centerline traces of one image line up with no hand rescaling. It replaces `width_mm`, `height_mm` and `at` (giving them together is an error). Without it everything works as before: the shape measures what you asked and goes at `at`. Besides `region_px` and `region_polygon_px`, `region_ellipse_px: [cx, cy, rx, ry]` (file pixels) traces only what lies inside an ellipse or circle.

**Stencil mode.** With `levels`, `stencil: {margin_mm, bridge_width_mm, min_strip_mm}` hands each band over as a ready **stencil**: the sheet (the common box of all the bands plus `margin_mm`, default 5) minus the band, **one object per band**, with loose islands tied by bridges `bridge_width_mm` wide (default 1.2; 0 = no bridges) and cleaned of specks and strips of material thinner than `min_strip_mm` (0.8; 0 = no cleaning). It runs the same `remove_small` and `bridges` operations; the strip cleaning rounds the corners of the material by half that value. Without `stencil`, each band comes out as the regions to cut.

**Centerline.** With `mode: "centerline"`, instead of the outline of each blob the trace gives the **axis** of each stroke as an open line (or a closed loop if the stroke closes on itself): a 1 mm line drawing comes out as one line, not as a two-sided oval. Use it for line art, hatching and single-stroke lettering. Strokes that cross in a straight line become one path (a "T" gives two lines, an "X" two), the ends reach where the stroke ends, and `spur_px` (default 5; 0 turns pruning off) drops the short stubs that thinning leaves at corners and ragged edges (raise it to about the stroke width for thick drawings). Without `layer` it goes to the first line layer (in a fill layer it warns: open lines are not cut there). It works with `width_mm`, `region_px` and `region_polygon_px`; it does not combine with `levels`. The app's trace dialog has it too, as "Centerline".

### `import_design`: a vector design into the open document

`open_document` on an SVG makes a separate document. To **put** a vector file into a document you already have (the app's tab too, in live or proposal mode), the agent uses `import_design`: `path` (an `svg`, `dxf`, `pdf`, `ai`, `lbrn` or `lbrn2` in an allowed folder), `at` (bottom-left corner of the box of what comes in, in mm), `width_mm` **or** `height_mm` to scale it proportionally (without them it keeps the file's real size; if the SVG has no physical units, the reply says its size was taken at 96 px per inch), and `layer` to send everything to one layer (without it, one layer per color, as when importing in the app). It returns the ids, the group, the layers, the box and the scale applied. Given a bitmap, the error tells the agent to use `import_image` or `trace_image`. Like the rest of the server, an SVG does not read images it links by path. A Tlaku object has no name field and the importer merges everything of one color into one object; with `one_object_per_element: true` (SVG only; also in the `import_svg` operation) each SVG element (`<path>`, `<rect>`...) becomes an object, and the reply carries `names`: **object id -> element name** (its `inkscape:label`, its `<title>` or its `id`; an element with none of those inherits the nearest group's; if almost every object shares that inherited name (at least 3 objects and 4 in 5), it is left out of `names` and a warning says so in one line). In `import_svg` that map goes in the operation's notes.

**Choosing what comes in, and what is material.** `only` and `skip` (lists of names; one ending in `*` is a prefix, like `"state_*"`) bring in just the elements you ask for, or leave out the extras (labels, sea, neighbouring countries), instead of importing everything and deleting by hand; the name is the one in the `names` reply (or the nearest group's if the element has none), and when nothing matches the error lists the names that exist. They imply `one_object_per_element`. An SVG in px gets its final width in one go with `width_mm` or `height_mm`, also in the `import_svg` operation (there, without `at`, the box stays where it is). The box is that of everything imported, **sea or background included**: to size by the real content, `fit_to` (a list of names, as in `only`) takes the box of just those elements for the scale and for `at`, and everything else is scaled by the same factor; or leave the background out with `skip`. The reply also carries `material`: how many **loose pieces** there are (closed outer contours), how many are under 1 mm, how many **holes** (nested contours) and how many open lines; with hundreds of small pieces it adds that this is lace that will hardly cut from one sheet, so you can discard the file before cleaning anything (in `import_svg` it goes in the notes). Long id lists are summarized: `created` holds the first 20, `created_more` how many are missing and `created_range` from where to where; `full_ids: true` gives them all.

### Text: direction and manual kerning in `add_text`

Besides `text`, `font`, `size_mm`, `at`, `align`, `valign`, `bold`, `italic`, `letter_spacing_mm`, `line_spacing` and `layer`, the `add_text` operation takes two optional parameters, the same ones the app's text panel has:

- **`direction`:** `auto` (the default: the first character with a strong direction decides, line by line), `ltr` or `rtl`. For Arabic and Hebrew the text is written in logical order, as typed, and the engine reorders it and joins the letters; `rtl` helps when the line does not start with a right-to-left letter (for example a number followed by Hebrew). The font has to contain those letters (`list_fonts`); the single-stroke font used by default does not.
- **`kerning`:** `{ pairs: [{ pair: "AV", value: -80 }], gaps: [{ index: 3, value: 25 }] }`. Values are in **thousandths of an em** (-1000 to 1000; negative brings the letters closer). `pairs` is a rule for every occurrence of a pair of **two** characters written in logical order (up to 200 pairs, no repeats); `gaps` adjusts one specific gap and wins over the pair: `index` is the position of the character that comes **after** the gap, counted from 0 over the whole text (each line break counts as one), so it goes from 1 to the last one (up to 500 gaps, no repeats).

Out-of-range values, a pair that does not have two characters, an index outside the text or a misspelled field name are rejected with a message that says which one it is, and the whole batch is left unapplied. What is saved goes into the document (`list_objects` and `get_object` return `direction`, only when it is `ltr` or `rtl`, and `kerning`, only when there are adjustments) and can be edited afterwards in the app's text panel.

### Cleaning a path and preparing a stencil

Six `apply_ops` operations for what a trace leaves behind or what a stencil needs. Like everything that edits, each batch is a single undo step.

- `simplify` (`ids`, `tolerance_mm` = 0.05, `smooth`): drops nodes without moving the outline further than the tolerance, the same as the app's "Optimize shapes". It reports the node count before and after. It is the fix `check_design` suggests (`fix_op`) for a `tiny_segments` warning.
- `remove_small` (`ids`, `min_area_mm2` and/or `min_size_mm`, `what`: `holes`, `islands` or `both`): deletes the holes and islands smaller than the limit, together with whatever is inside them, and leaves the rest alone (no out-and-back offsets). If everything is under the limit it does not delete the object.
- `bridges` (`ids`, `width_mm`, `min_per_island` = 2, `angle_deg`): in a stencil (the sheet is the material, the holes are what gets cut), joins every loose island (the centre of an "O") to the surrounding material with strips of that width along the shortest path, keeping the even-odd rule. Nested islands are joined in a chain. It reports the islands found, the bridges placed and how many were left unjoined. These are not a layer's cut tabs: those leave one point of the outline uncut.

- `fill_holes` (`ids`, `max_area_mm2`): removes the holes and keeps the outer silhouette (with whatever sits inside each hole); with `max_area_mm2` only the holes smaller than that. Handy to get the cut outline of a crest whose inside is light. If the outer outline is **open** there is no silhouette to compute: it warns and you close it first (`close`, or `offset`). If the crest's outline and its details are separate objects, union them with `boolean` first. After filling it discards trace slivers (loose pieces under 0.05 mm2 or narrower than 0.1 mm) and says so in the note.
- `polar_array` (`ids`, `count`, `center_mm`, `angle_deg` = 360, `rotate_copies` = true, `id`): **real** copies around a center, like the app's "circular array" (same rule as the virtual arrays: at 360 degrees they are spread without repeating the original; with less, the arc includes both ends). `count` includes the original (8 = 7 new copies); the ids are treated as one block; the copies go in a group `<id>_polar`. Without `center_mm` it uses the center of the whole design, and if that is the object's own center it asks you for one.
- `split` (`ids`, `keep_holes` = true, `min_size_mm`): breaks an object that holds many regions (an SVG map of states, a trace) into **one object per closed region**, like the app's "Break apart": each region keeps its holes, an island inside a hole becomes its own piece and open strokes go one per object. Ids are `<id>_1`..`<id>_N`, in the same layer and in a group `<id>` (use that id to move them all); the original object goes away. The reply says how many pieces there are and the boxes of the first ones. With `keep_holes: false` every contour becomes its own object. With `min_size_mm` it does not create the pieces whose longest side is smaller (specks and loose islands of a trace); if only one is left, the object keeps its id.
- `morph` (`ids`, `kind`: `open` or `close`, `radius_mm`, `join`): morphological opening or closing of **each object on its own and in place** (same id, layer and group; pieces never merge with each other). Opening (shrink, then grow back) removes slivers and anything narrower than twice the radius and rounds convex corners; closing (grow, then shrink back) fills slits narrower than that. An object that would vanish is left as it was, with a warning. It is the cleanup of a 30-piece puzzle in one operation. With `keep_shared_edges` (default `true`), pieces in the list that shared an edge (a puzzle, the states of a map) keep it: next to its neighbour each piece keeps its original outline and never grows over it, so no gaps or overlaps open up; only the outer edges and the inside of each piece change. An object lying on top of another (a background covering everything) does not count as a neighbour. With `false` every piece goes alone, as before. If some pairs that used to touch still end up with a gap or an overlap larger than 0.05 mm (a tab narrower than twice the radius that joined two pieces vanishes with opening, or the neighbour was not in `ids`), the reply names them (`A/B`, up to 6) without changing the result.
- `flatten` (`ids` in **painting order**, the last one on top; `min_area_mm2`, default 0.05): flattens a map SVG whose pieces are stacked and overlapping. Each object becomes "itself minus the union of the ones after it", in place (same id, layer and group; nothing merges). Objects left empty or under the minimum area are deleted and the reply says which. With `ids: ["state_*"]` the order is the document's. It replaces dozens of hand-made `difference` booleans. When an SVG is imported the reply groups the ids by **source fill** (`none` or `#rrggbb`, including fills set by CSS classes) and the document keeps it (`source_fills`, optional): an object with fill `none` (outline, border) paints nothing, so `flatten` leaves it as it is and does not cut the others. If `flatten` empties more than half of the objects the reply warns and suggests undoing. The note about deleted objects lists **every one** (up to 40) with the area it was left with, so you can find the missing piece. `unfilled: "cover"` (default `ignore`) treats closed objects without fill as ordinary pieces that cover the earlier ones, for an outline that is really a piece in the design (a city drawn without fill); with `ignore`, the reply names the unfilled outlines that sit over a filled object (`city (over state)`) and suggests `cover`.
- `rename` (`map`: `{"old_id": "new_id"}`): changes the id of objects without touching their geometry, to give meaningful names to what an import produces (`raw_3` becomes `sonora`). It is a map and not two lists so they cannot fall out of step; a key can be an object id or the name of a **group** (changed in all its members; subgroups are written `a/b`; the members' ids do not change). The changes are simultaneous, so two ids can swap names. It fails, changing nothing, if an id does not exist, if a new name is already used by another object or group, if it is repeated or is not a valid id (1 to 64 letters, digits, `_`, `-`, `.`); a locked object is not renamed either. The source fill (`source_fills`) and a group's generator record follow the new name. One undo step.
- `group` (`ids`, `name`) and `ungroup` (`ids`): `group` puts loose objects (or groups, or an `x_*` prefix) in one **top-level group** with that name, so they move, scale or go through `arrange` as a single piece without being merged with a `boolean`. If they were already in a group, the top-level one is replaced and subgroups stay (`a/b` becomes `new/b`). Name rules as in `rename`: one valid id (no `/`) that is not an object id; a group that already exists with that name and has members outside `ids` **is rejected** (to merge, include the group in `ids`: `{"ids": ["old", "loose"], "name": "old"}`). `ungroup` removes the top-level group (`a/b` becomes `b`; a group id frees all its members). Locked objects are not grouped. A part generator's record is left alone. One undo step.
- `offset` with `each: true` offsets **object by object** instead of fusing them: one result per object (`<result>_1`...), or, with `keep_inputs: false`, each object changes in place (for example to shrink every piece by the kerf).
- **Prefix ids:** in any operation, an id ending in `*` selects every object (or group) whose id starts like that: `{"op": "delete", "ids": "country_*"}`. It also works in the `ids` of `tlaku_render_view`, `tlaku_compare_with_reference`, `tlaku_check_design`, `tlaku_measure`, `tlaku_arrange` and `tlaku_export` (`"ids": ["p_*"]`). With `boolean` and `kind: "union"` it is also how to fuse the contours of a trace into one object (`"a": "stroke_*"`).
- **Compact replies:** `apply_ops` lists at most 20 ids in each of `created`, `changed` and `deleted` (and 20 boxes in `objects`), with `more` (how many are missing) and `ranges` (first and last id and the total); repeated notes are trimmed. `full_ids: true` returns everything.
- An `add_text` with the default font (Hershey, single-stroke) in a **fill** layer warns in the same reply: fill only hatches closed shapes and that text would not engrave; the note suggests an outline font (`list_fonts`) or a line layer.
- `import_image` with a `layer` that does not exist creates it in **image** mode (if it already exists in another mode it is left alone and a warning is given).

`boolean` treats each object as its own region: in a union, an object lying inside another one is welded to it (it used to count as a hole), and rectangles overlapping a contour end up as one outline. To make a hole use `difference`.

### Photos to engrave: layer settings, crop and view

- `set_layer` takes an `image` object with the layer's engraving settings, the same ones the document has and with the same ranges: `mode` (`threshold`, `floyd`, `jarvis`, `stucki`, `atkinson`, `bayer4`, `grayscale`, `halftone`, `newsprint`, `sketch`), `threshold`, `brightness` and `contrast` (-1 to 1), `gamma`, `invert`, `dot_width`, `halftone_cell`, `halftone_angle`, `pass_through`, `enhance_radius`, `enhance_amount`, `denoise` and `interval_mm`. Only what is given changes; image layers report their settings under `image`.
- `import_image` with `crop_px` `[x, y, width, height]` (pixels of the original, origin at the top-left) keeps that rectangle, and the size in mm (`width_mm` or `height_mm`) measures **the cropped area**. The document cannot crop an image, so the server writes a cropped copy next to the file (`<name>.tlaku-crop-x-y-w-h.png`, always inside an allowed folder) and the object points to it. If `width_mm` and `height_mm` are both given with a different proportion than the image's, the image is **not stretched**: the call fails with an error that suggests a centered `crop_px`.
- `render_view` draws raster images as they would be engraved: the image layer with its brightness, contrast, gamma and inversion **and its dithering** (the same engine as the engraving; `dither_preview: false` leaves them in smooth grays). If the PNG cannot resolve the layer's real grid (for example 0.1 mm in a view of the whole bed) it draws the dithering on the finest grid that fits and says so in `warnings`; with `region_mm` on a small area you see the real dots. `layers: ["Engrave"]` (names or `#rrggbb`) shows a single layer, and the view fits it.
- `render_view` with `color_by: "object"` (default `"layer"`) paints **each object in its own color** from a fixed 12-color palette (light fill and outline; the document's object *i* uses color *i* modulo 12, so it does not change when filtering with `ids`) to tell the pieces of a puzzle or a layout apart. The reply carries `object_colors` (`{id, color}`, the first 60, with `object_colors_more` for the rest). Raster images are unchanged.
- `render_view` with `label_objects: true` writes **a number on every object** (1, 2, 3… in document order, at the point deepest inside the piece rather than the centre of its box) and the reply carries `labels` (`{n, id}`; up to 300 objects, with `labels_more` for those left unnumbered). Use it to recognise pieces whose id says nothing: an SVG without names gives `svg_1`, `svg_2`… When importing with `one_object_per_element`, if some objects have no name of their own the reply says so and points to this view, so they can be named with `rename`. A name carried by almost every element belongs to their group (the SVG layer) and is left out of the names, in the `import_svg` of `apply_ops` as well.

### `check_design`: can it be cut?

It reads the document (changes nothing) and returns a report with `ok` (true when there are no errors) and a list of findings, each with a severity (`error`, `warning`, `info`), the objects involved, where to look, how to fix it in words and, when possible, **the ready-made `apply_ops` operation** (`fix_op`). It checks:

- **Open contours** in cut or fill layers, and whether `close` can seal them.
- **Duplicated or overlapping lines** (they would be cut twice) and edges two pieces share.
- **Islands**: a piece inside a hole (the center of an "O") that falls out when cut.
- **Outside the bed** (with the size the agent gave when opening the document). If the last `arrange` used several sheets, each piece is checked against **its sheet** (sheets 2 and up sit to the right of the bed and are not an error); in a reopened document the sheets come back from the file (`sheet_mm` can name others). A piece that falls entirely inside **any** sheet of the row, even past the ones `arrange` left (the AI placed a third by hand), is not an error: it is one more sheet, and the reply says so in `limitations`. A piece that crosses the gap between two sheets, or sticks out above or below, is still `outside_bed`.
- **Pieces and holes smaller than the material allows**, if the agent passes `material_thickness_mm` (pieces at least 1x the thickness, holes at least 1.5x) and `kerf_mm` (the cut removes material: pieces come out smaller and holes bigger).
- **Narrow necks and thin strips**, measured on the real shape and not on its box (`narrow_neck`): the part of a piece narrower than `min_width_mm` (by default the material thickness, or twice the kerf if only the kerf is given), with where it is. A bone shape with a thin neck is reported; a wide rectangle is not.
- **Tiny segments** and contours that **cross themselves**.
- **Layers with output switched off** that hold objects.

Issues with the same code and level are **grouped**: three or more come as a single finding with `count`, the first ids, the total mm for `shared_edge` and `duplicate`, an example and, if all asked for the same fix, one `fix_op` with every id (a puzzle no longer gives one `shared_edge` per piece). `expand: true` gives them one by one. If something is expected (pieces that touch on purpose), `allow: ["shared_edge"]` stops reporting it and notes it in `limitations`. An object is only a `duplicate` (error, with `delete`) when **one single other object** covers almost all of it and is itself almost all covered by it, that is, a copy; a piece surrounded by several neighbours, or fitted into the hole of another, gives `shared_edge` even if its whole outline is shared.

A layer of more than 40,000 points (typical of a photo trace) is checked on a **simplified copy** (tolerance tied to the minimum width; `limitations` says which and how many points) instead of being skipped, for both necks and self-crossings; necks are then measured with an error of about 2x that tolerance.

It is not the same as the app's [Check design](07b-revisar-diseno.md): the thresholds differ (for example, here an open contour counts as closable by `close` when the gap is 0.1 mm or less, or up to 10 mm if the agent asks for it). Use it as a first pass and leave the app's check for the end.

### `inspect_image` and `compare_with_reference`: from image to part, with numbers

Two tools close the loop of turning an image into a part (the agent does not have to judge only by eye):

- **`inspect_image`** looks at an image (an allowed file, or an image object of the document) and changes nothing. It returns its size in pixels, a brightness histogram, the **suggested threshold** (Otsu) and whether to invert it, the approximate number of colors, whether it has transparency, and a **guess of what it is** with the reason: *silhouette* (solid shape: trace it to cut), *line art* (thin strokes: trace it to engrave), *photo* (engrave it as a raster, do not trace it), *mixed* (a toned illustration on a light background counts here, with a hint to trace by tones with `levels`) or *blank*. If it is a two-tone line drawing with thin strokes of an even width (a sketch, a signature, hand lettering) and no filled areas, it also recommends tracing with `mode: "centerline"` (field `suggested_trace.mode`, with the typical stroke width in `stroke_width_px`) so each stroke comes out as a single line instead of a double outline; for silhouettes, drawings with filled areas and photos it does not suggest it. A 256 px thumbnail comes only if the agent asks for it. If the real size is unknown it says so: the agent should ask you for it. A crest, emblem or logo of a few flat colors (about 8 colors cover 90% of the pixels and most of the image is smooth areas) is not called a photo even if it has many mid-tones: it comes out as *mixed*, with the suggestion to trace by tones.
- **`compare_with_reference`** draws the design (or some ids) and the reference image binarized on the same grid and returns the **IoU** (1 = identical), the mm2 of design that sticks out and of reference that is missing, and a **3x3 or 4x4 breakdown** that says in which region they differ. It by default it fits the **ink box of the reference** (loose specks left out) to the box of what is compared, keeping the proportions, and the reply says what it did (`alignment.method`, the box in pixels and the specks ignored); or by the placement of an image object (`align: placement`), or into a box the agent gives (`reference_box_mm`, which by default holds the **shape**, like `width_mm` when tracing; `reference_box_of: image` puts the whole image with its margins there). `reference_crop_px` uses only a rectangle of the reference. If only some layers or ids are compared, prefer `reference_box_mm`. With `diff_image` (or `save_to`, in an allowed folder) it also draws a picture: red where the design sticks out, blue where it is missing. The agent iterates: it fixes the worst region and compares again. As a rule of thumb, above 0.9 is a close match. **Same rules as the trace.** The server remembers, per layer and while the document stays open, how it was traced (threshold, invert, `levels` tone band, stencil, region and frame). If `threshold`/`invert` are not given, the comparison uses those rules and the reply says where they came from (`threshold_from`: given, the layer's trace, or the one `inspect_image` suggests); a layer that holds one band is compared with its band, not with a threshold, and the trace's region and frame (`image_frame_mm`) are repeated, so no hand-made mask or box is needed (`alignment.mode: "frame"`). If the chosen layers were traced with different rules, nothing is reused and a warning says so. **Single-value masks:** an all-black reference (a shape filling the frame) or an all-white one (an empty mask) is valid: the black one gives an IoU close to 1 if the object covers the whole frame, and the white one gives IoU 0 with a warning (it is aligned using the whole image). An image that is not uniform and has no shape at the given threshold is still an error. `on_layers` compares a whole layer or several; `mask_ellipse_px: [cx, cy, rx, ry]` cuts with an ellipse instead of a polygon. With `stencil: true` (or by itself, when the layer was traced as a stencil) the **cut-outs** of the sheet are compared with the shape of the reference, so the frame of the sheet does not count as an error.

### `segment_image`: layered art by color regions

When splitting by brightness (`levels` of `trace_image`) is not enough, as in a landscape by depth (sky, far and near mountains, forest, foreground), `segment_image` groups the pixels by **color and position** and changes no document. It works in two steps with the **same settings**, which the server remembers per image:

1. With `clusters` (3 to 12 is usually enough) it returns the groups numbered **from the top down** (1 is the highest of the image, usually the farthest) with their mean color, % of area, box in pixels of the original image and mean height, and a **preview** PNG with the groups colored and numbered (`<image>.tlaku-segments.png`, next to the image, in the allowed folder). `y_weight` (0 to 2; 0.3 to 0.6 in a landscape) makes height count: two areas of the same color at different heights split. `region_px` limits the analysis to a rectangle; `smooth_px` and `min_region_px` remove specks and merge small regions into their neighbor. The result is deterministic: the same image and settings give the same groups.
2. With `write_masks: [{name, clusters: [ids]}]` (back to front) it writes one black-and-white mask PNG per entry (`<image>.tlaku-mask-<name>.png`; **black = shape**). With `cumulative: true` layer *n* is the union of the groups of masks *n* to the last one (everything in front of it), like stacked wood layers (this is the intended behavior: each layer carries what is in front of it so there are no holes; the `clusters` field of each mask in the reply lists its final groups). To leave some groups out of one particular mask, for example the foreground in the back layers, give `exclude_clusters: [ids]` in that entry: they are removed from that mask only. Each mask is **exactly the pixel size of the original image** (or of the region) and is traced afterwards with `trace_image` like any image. **You do not need to repeat the settings:** a call with `path` and `write_masks` that omits `clusters`, `region_px`, `y_weight`, `smooth_px` or `min_region_px` takes what is missing from the last segmentation of that image (if the file did not change) and the reply says so in `reused_settings`. If you give them and they differ, it segments again and the group numbers are those of that call; with no previous segmentation the usual defaults apply.

Traced shapes are sized by their own box, so tracing every mask with the same `width_mm` would leave them at different scales: give `segment_image` `width_mm` (the real width of the **whole** image or region) and, if you want, `at`, and each mask comes with `trace: {image_frame_mm}` to pass as is to `trace_image`. The mask has the size of the image or region, so all layers keep the same scale and position even when the trace drops specks.

### `measure`: sizes and time

For each object and for the whole set it gives: box and size, center, **material area** (holes subtract) and **cut length**; the **distance** between two points or objects and the **smallest gap** between their outlines; and an **estimated run time**. The time uses a generic machine profile and connects to nothing: treat it as an order of magnitude only. Raster images are not included.

## An example: from an image to a keychain

You have `~/Tlaku/cat.png` (a black silhouette on white) and 3 mm material. What follows is what you would see in the chat; each step names the tool the agent uses.

> **You:** Make a keychain from the silhouette in `cat.png`. 40 mm wide, with an 8 mm loop for the ring, and my name "Ana" engraved. 3 mm plywood.
>
> **Agent:** *(opens a document and traces the image: `open_document` with a 300 x 200 bed, `trace_image` with `path: "cat.png"`, `width_mm: 40`, layer "Cut")* I traced the silhouette: one closed shape, 40 x 36.2 mm, 58 nodes. In the preview the red line follows the outline well, ears included.
>
> **Agent:** *(`apply_ops`)* I added the loop: an 8 mm circle with a 4 mm hole, joined to the silhouette with a boolean union. The text "Ana" goes on the "Engrave" layer, 6 mm tall.
>
> **Agent:** *(`check_design` with `material_thickness_mm: 3` and `kerf_mm: 0.2`)* One warning: the ring hole (4 mm) is smaller than 1.5 times the thickness (4.5 mm). I will enlarge it to 5 mm.
>
> **Agent:** *(`apply_ops`, then `check_design` again: no errors, no warnings, and `render_view`)* Done: the outline, loop and engraved text look right. Estimated time: about 2 minutes. I saved the project as `~/Tlaku/cat-keychain.tlaku`.
>
> **You:** *(you open `cat-keychain.tlaku` in Tlaku, run Check design, test at low power and send it)*

The numbers in the example are illustrative; what matters is the order: **inspect, build with shapes, trace only what is organic, separate cut from engraving, check, look, repeat**. The server's own instructions recommend the same flow to the agent.

## Shortcuts (prompts)

The server offers three shortcuts: starter texts that tell the agent in which order to use the tools. They are a convenience, **never the only way**: everything they do can be asked in your own words, and some clients (VS Code, for one) do not show them.

| Shortcut | What it asks | What the agent does |
|---|---|---|
| `image_to_part` | `image_path` (the image, in an allowed folder) and, if you know it, `width_mm` | Inspects the image, builds with shapes or traces at the real size, checks with `check_design`, compares with the image until the IoU is at least 0.9, and looks at the result. If you did not give the size, it asks you. |
| `box_to_size` | `width_mm`, `height_mm`, `depth_mm`, `thickness_mm` and, optionally, `kerf_mm` | Generates a finger-jointed box (`generate_part`) with those outer sizes, checks it with the thickness and kerf, measures it and tells you the parts. |
| `text_to_engrave` | `text` and, optionally, `font` | Adds the text as outlines (`apply_ops`), puts it on an engrave layer, checks it, measures it and looks at it. |

How to invoke them depends on the client:

- **Claude Code:** type `/` and search for `tlaku`: each shortcut is listed as `/tlaku:image_to_part (MCP)`, and it can also be typed as `/mcp__tlaku__image_to_part` (with the name you gave the server in `claude mcp add`). Values go separated by spaces, in the order of the table: `/mcp__tlaku__box_to_size 100 40 80 3 0.15` (width, height, depth, thickness and kerf, in mm). If your version shows something different, type `/` and search for the name.
- **Other clients:** Cursor and several others show them as commands or templates of the server; Claude Desktop and Antigravity are not confirmed, and VS Code does not expose them. If your client does not show them, ask the agent for the same thing in words: "inspect `cat.png`, trace it at 120 mm wide, check it and compare it with the image".

### Asking for the real size

Tracing or importing an image needs its real size in mm. If the agent does not give it, the tool fails with a clear error and the agent should ask you. If your client also supports **questions from the server to the user** (elicitation), `trace_image` and `import_image` show you a short form with one number ("how wide should it be, in mm?"). If you answer, the tool goes on with that width. If you cancel, your client does not support it, or you do not answer within 2 minutes, everything goes on as usual: the agent gets the error and asks you in the chat. If the agent already gave `width_mm` or `height_mm`, you are not asked anything.

## Known limits

- **File mode by default.** Without the [live connection](#live-connection-let-the-agent-work-on-the-design-you-have-open), the agent edits in-memory copies; it cannot see or change the project you have open in the app. To work together, save the `.tlaku` and open it in Tlaku, or turn the live connection on.
- **Tracing:** only `png`, `jpg`, `jpeg` and `bmp`; an image over 8192 px per side or 16 megapixels is shrunk before tracing (and refused over 20,000 px per side or 100 megapixels); up to 2000 shapes per trace. A photo or a noisy image yields too many shapes: use `import_image`. There is no numeric fidelity score (IoU) for a trace.
- **`check_design` finds narrow necks down to about 0.1 mm**, and counts sharp tips (under about 50 degrees) as narrow; it needs `min_width_mm`, `material_thickness_mm` or `kerf_mm` to run. Holes and small pieces are still checked by their box. It does not check text for self-crossings. Contours with more than 40,000 points are checked on a simplified copy and `limitations` says so. On huge layers (over 150,000 points for duplicates, or 4000 closed contours for islands and sizes) that part is skipped and `limitations` says so.
- **The `island` warning is per object.** It counts loose material inside a hole **of the same object** (the centre of an "O"). A puzzle, or pieces inside a frame, are separate objects on purpose: they are not islands and it does not warn. It does not warn in layers that do not cut (fill, image, or output off) either.
- **Estimated time:** a generic profile, not your machine's, and without raster images.
- **Caps:** 200 operations per batch, 20,000 objects per document, 32 open documents, 50 undo steps per document, SVG text up to 4 MB and files up to 64 MB.
- **Pictures** returned by the server (previews and traces) reach the client, and how it shows them is up to it; some clients fold them or do not paint them. Each one is also saved as a PNG in a temporary folder (the path is in the reply).
- **One agent at a time:** apart from `base_revision`, the server does not coordinate several agents on the same document.

## If something goes wrong

- **The client does not see the tools:** copy the block again from **Help > Connect an AI Agent (MCP)…** (the path must be the full path to an executable file; on macOS, open the app once first), restart the client and read its MCP log. Try the command by hand in a terminal: `<Tlaku program> mcp --allow-dir ~/Tlaku` should sit waiting and write nothing to standard output (that channel belongs to the protocol; warnings go to stderr).
- **"Path ... is outside the allowed folders":** the file is not inside any `--allow-dir` folder. Copy it there or add another folder.
- **An agent error** always says what failed and how to fix it; `apply_ops` batches are applied completely or change nothing.

## The live agent: working on the open tab

With Tlaku open and the **live connection** on (**Help > Connect an AI Agent (MCP)...**), the agent can work on the design you are looking at instead of on a file. Nothing else needs configuring in the client: it is the same `tlaku mcp` server, which finds the app on its own. The allowed folders (`--allow-dir`) still rule everything that reads or writes the disk.

**Tools**

| Tool | What it does |
|---|---|
| `app_status` | Is Tlaku open and live? Returns the tabs: id, name, file, revision, which one is active and whether a running task blocks it. If the app is closed or the switch is off it **does not fail**: it says `live: false` and what to do. |
| `open_document` with `{"app": true}` (and `tab_id` for a tab other than the active one) | Loads that tab's design into a **linked** `doc_id`. From then on every change by the agent is applied to the server's copy and to the tab. |
| `open_in_app` with `doc_id` or `path` | Shows a design in the app and brings it to the front. With a `doc_id` that is not linked, it first saves it as a `.tlaku` (inside an allowed folder; `save_as` picks the file) and opens it in a new tab. With a `doc_id` that is already linked it only brings the window to the front. |

**What happens with each batch**

- `apply_ops`, `arrange`, `generate_part`, `trace_image`, `import_image`, `import_design` and `set_layer` are applied to the agent's copy and, if the app accepts them, land in the tab as **one history entry** called "Agent: ..." (with the batch label). **Undo** in Tlaku removes the whole batch.
- If **you changed the design while the agent was working**, the batch is refused: the app reports a conflict, the change is **not** kept anywhere and the agent gets an error that explains it. Its copy is re-read from the app, so it sees your changes before trying again. Nothing is overwritten blindly.
- If the tab is the source of a **running job**, it cannot be changed: the agent gets an error and nothing is touched.
- `undo` on a linked document sends the previous state as a new batch (in the app it shows as "Agent: undo: ...", which can also be undone). If you changed something in between it reports a conflict instead of overwriting it. You can undo in the app yourself whenever you like.
- If the app closes or the connection is switched off mid-session, the agent gets a clear message ("Tlaku is not open..." or "Live connection is off..."); the next attempt reconnects by itself.

**Safety.** The bridge can only read and replace documents, open a file and bring the window to the front. Neither this mode nor any new tool connects to, moves, frames or sends anything to the machine: you are still the one who reviews and sends the job from the app.

**Example: "design it and leave it open in Tlaku for me"**

> **You:** Make me a 60 x 40 mm plate with my name engraved and leave it open in Tlaku.
>
> **Agent:** *(`app_status`)* Tlaku is open, with an active tab "Untitled". *(`open_document` with `app: true`)* Opened. *(`apply_ops`)* I added the plate and the text. *(`check_design`, `render_view`)* Everything is closed and inside the bed; here is how it looks. It is in your tab now: take a look and, if you do not like it, undo once ("Agent: plate with name").
>
> **You:** Add two holes to hang it.
>
> **Agent:** *(`apply_ops`, another small batch)* Done.

If Tlaku is not open, the agent can still design in file mode, save the `.tlaku` and, once you open the app, use `open_in_app` to show it to you; if it cannot, it will tell you how to open the app and turn the connection on.

### Proposal mode: you decide before anything changes

If you would rather review before the agent touches your design, ask it to work **in proposal mode** (it opens the tab with `open_document` and `{"app": true, "propose": true}`). In that mode:

- Its changes stay in **its own copy**: your tab does not move.
- When it is done, `propose_in_app` shows you a window with the **current and the proposed design side by side** (new or changed shapes highlighted), the agent's label, a summary ("2 new objects…") and two large buttons: **Apply** and **Discard**. Tlaku comes to the front so you see it.
- **Apply** becomes **a single history entry** ("Agent: …"); one Undo removes it all. **Discard** (or Esc) changes nothing; the agent is told, its copy goes back to yours and it will ask what you prefer.
- If you **change the design while the window is open**, or time runs out (2 minutes by default), or you close the tab, the proposal **expires** by itself and nothing is applied; the agent knows.
- While a proposal is open in that tab, the agent cannot change it any other way. If a job is running from the tab, **Apply** is disabled.
- Nothing is ever sent to the machine: neither applying nor discarding connects it, moves it or starts jobs.

**Deciding in the chat itself.** If your AI client supports **MCP Apps** (a protocol extension that lets a server show a small view inside the conversation), the proposal also appears as a card in the chat: a preview of the proposed design and the **Apply** and **Discard** buttons. You decide wherever is handier: **the first decision wins**, and the other place catches up (the card shows "applied" or "discarded", and the Tlaku window closes). The Tlaku window **keeps working exactly as before** and is the only way in clients without MCP Apps. According to the protocol documentation, Claude (web and Claude Desktop), GitHub Copilot in VS Code, Goose, Postman and others support them today; **it has not been tested with each one**, and the list changes over time. If the card does not show up in yours, decide in the Tlaku window. The agent cannot press those buttons for you: the decision is always yours.

If your Tlaku is older than this mode, the agent gets a clear message asking you to update the app. If it is older than the chat card, the card says it cannot decide and the Tlaku window still works.

---

Next: [Designing from a tablet](06c-disenar-desde-tablet.md)
