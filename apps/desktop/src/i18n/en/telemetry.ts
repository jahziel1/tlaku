/**
 * Anonymous usage and error data: the first-launch card and Help > "What data Tlaku sends...".
 * Design: `docs/diseno-telemetria.md`. Every key starts with `telemetry.`.
 */
export const telemetry = {
  'telemetry.cmd': 'What data Tlaku sends…',

  // ---- first-launch card ----
  'telemetry.notice.title': 'Anonymous data',
  'telemetry.notice.text': 'Tlaku sends anonymous usage and error data so it can improve. Never your designs or files.',
  'telemetry.notice.see': 'See what is sent',
  'telemetry.notice.ok': 'Got it',

  // ---- dialog ----
  'telemetry.title': 'What data Tlaku sends',
  'telemetry.intro': 'Tlaku counts how it is used and what fails, to decide what to improve. These are counts and codes, not your work: there is no account, no identifier that follows you from one day to the next, and the server does not store your IP address.',
  'telemetry.sends.title': 'What is sent',
  'telemetry.sends.1': 'The Tlaku version, your operating system and its major number, the processor type, the interface language, how it was installed and whether you use simple or full mode.',
  'telemetry.sends.2': 'How many times each command was used (for example "rectangle"), without the order or the time.',
  'telemetry.sends.3': 'The kind of machine you connect (GRBL, Ruida, galvo…), the firmware name it reports (only for GRBL- and Marlin-type machines), the work area rounded to 50 mm, and whether the connection worked or which code it failed with.',
  'telemetry.sends.4': 'How each job ended (finished, cancelled, error or alarm), its type (cut, engrave, mixed), and its duration and number of layers only as ranges, such as "5-15 minutes".',
  'telemetry.sends.5': 'Stable error codes and, if Tlaku crashes, the module and line of its own code. Never the text of the message.',
  'telemetry.never.title': 'What is never sent',
  'telemetry.never.text': 'Designs, previews or G-code; file names or paths; text, layer, material or profile names; ports, IP addresses or network names; serial numbers; your computer or user name; your location or the exact time of each action.',
  'telemetry.noid': 'There is no fixed identifier for your installation: each launch carries a random number and each day another one, discarded at midnight. It lets us count active installs per day without following anyone.',
  'telemetry.state.on': 'This build of Tlaku sends this data: when it opens, 15 minutes later and then every 4 hours of use, never while a job is running and never when closing.',
  'telemetry.state.off': 'This build of Tlaku sends nothing: it does not include the server address. Below is the sample batch as it would go out in an official build.',
  'telemetry.batch.title': 'The next batch, exactly as it would go out',
  'telemetry.batch.hint': 'It is built from what happened since the last send and refreshed each time you open this dialog.',
  'telemetry.batch.loading': 'Reading the next batch…',
  'telemetry.batch.error': 'Could not read the next batch: {error}',
  'telemetry.batch.copy': 'Copy the batch',
  'telemetry.page': 'Public privacy page',
  'telemetry.pageFailed': 'Could not open the browser. The address is {url}',
  'telemetry.manual': 'Open the manual chapter',
};
