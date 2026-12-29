// DETAILED DOCUMENTATION — the "Documentation" tab of Help (aide.en.html).
// Same ids and images as documentation.js.
window.DOCUMENTATION = [
["The desktop", [
["bureau", "The four bars", "barres", `
<p>NeuraDesk puts four bars around the screen and leaves the middle to your windows: the <b>dock</b> on the left, the <b>top bar</b>, the <b>applet zones</b> on the right and the <b>bottom bar</b>. Each has its own thickness and can be hidden (Settings).</p>
<p><kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> opens Settings. "Restore appearance" brings back the original colours, sizes and bars.</p>`],
["dock", "The dock (left)", "w-dock", `
<p>Pinned and running applications. Icons grow on hover, a marker shows open windows, and hovering shows live previews.</p>
<ul><li>Drag an icon to move it; <kbd>Ctrl</kbd>+drag moves it to another bar.</li>
<li>It can hold folders, sub-docks and zones.</li>
<li>The logo on top opens the Dash; right-click it for settings, reload, "How it works" and "About".</li></ul><p><b>Right-click a preview</b>: move the window to another desktop or a new one, or show it on all desktops (Windows 11 24H2 or later).</p>`],
["zones", "Zones, spacers and separators", "w-zones", `
<p>The right bar groups icons into named <b>zones</b>. A zone moves with all its content.</p>
<ul><li><kbd>Ctrl</kbd>+right-click: adds a spacer (or asks to delete an existing one).</li>
<li><kbd>Shift</kbd>+right-click on a side bar: adds a zone separator.</li>
<li>Right-click a spacer: its size. A locked bar or zone does not move.</li></ul>`],
["barre-bas", "The bottom bar", "w-barre-bas", `<p>Open windows, which you can reorder by dragging, and shortcuts to folders and drives (right-click: folder menu). Wireless device batteries show on the right.</p>`],
["sous-dock", "Folders: fan and browser", "sous-dock", `<p>Hovering a folder of the bottom bar fans out its content. Its folder dash browses files; "Show" on a video plays it inside NeuraDesk (with VLC).</p>`],
["dash", "The Dash", "dash", `
<p>The grid of all applications, in categories you manage.</p>
<ul><li>Search by name, initials ("vsc"), a misspelt name or purpose ("browser"). <kbd>Enter</kbd> launches the first tile; your choices move up.</li>
<li>Pin by dragging an icon or from its menu. You can add a portable program (an .exe without installer).</li>
<li>Right-click a program: "Uninstall" opens its uninstaller after confirmation.</li></ul>`],
["recherche", "Single search (Alt+Space)", "recherche", `
<p><kbd>Alt</kbd>+<kbd>Space</kbd> from any program: applications, settings, commands, calculations (<code>12*(3+4)</code>) and files (with Everything).</p>
<ul><li>"File contents" tab (text, Word, Excel, PowerPoint, PDF) and "Images" (text visible in your pictures, off by default; the same place erases the index).</li>
<li><kbd>Enter</kbd> opens, <kbd>Ctrl</kbd>+<kbd>Enter</kbd> opens the location, right-click copies the path; drag a result into an e-mail or folder.</li>
<li>Filters: <code>*.pdf invoice</code>, <code>ext:mp4;mkv</code>, <code>dm:today</code>.</li></ul>`],
]],
["Top bar and widgets", [
["widget-bureaux", "Virtual desktops", "w-bureaux", `<p>One dot per desktop, on the left: click to switch, hover for a preview. Drag a window preview to drop it elsewhere, including another screen.</p>`],
["widget-media", "Media controls", "w-media", `<p>Previous, play/pause and next, with the current title, whenever a player or tab is playing.</p>`],
["widget-horloge", "Clock, bell and note", "w-horloge", `<p>The clock opens the calendar; <b>right-click</b> it for the notification history. The bell flags reminders, the note icon a note to remember, the timer icon a running countdown.</p>`],
["widget-systeme", "PC and network state", "w-systeme", `<p>NUM and CAPS indicators, refresh rate, CPU, memory and network speeds. <b>Right-click</b> the system monitor: Windows Task Manager. Two lights show the microphone and camera while an application uses them.</p>`],
["widget-zone", "Notification area and power", "w-zone", `<p>Program notification icons, with the application's real menu on right-click; network, sound and power button at the right end.</p>`],
["widget-boutons", "Top bar buttons", "w-horloge", `<ul><li><b>Show desktop</b>, at the left end.</li><li><b>Hide the interface</b>, right of the clock.</li><li><b>Recording light</b> with its duration, while a recording runs.</li><li><b>Fallback Settings icon</b>, so Settings can always be found.</li></ul>`],
["widget-limites", "AI subscription limits", "r-limites", `<p>Settings ▸ Widgets: shows how much of your Claude Code and Codex limits (5 hours · 7 days) is used, in the bar you choose.</p>`],
["widget-batterie", "Device batteries", "w-batterie", `<p>A gauge for the lowest wireless device, then a level per device; the tooltip gives state and estimated time left. One alert below the threshold (20 % by default); names and hiding in Settings. The "Battery" applet reads right away.</p>`],
["widgets-scriptes-doc", "Scripted widgets", "r-widgets", `<p>A small <code>.rhai</code> file in <code>%APPDATA%\\NeuraDesk\\mods</code> shows short text in the bar you choose. Settings ▸ Widgets ▸ Scripted widgets: add an example, tick it, pick a bar (six at most). No access to programs or files; network only to declared hosts. See "Writing a scripted widget" in the Help tab.</p>`],
]],
["Everyday tools", [
["clipboard", "Clipboard", "clipboard", `<p>The history of what you copied.</p><ul><li>Search; a chosen item can be copied again, edited, saved or deleted; an image can be rotated.</li><li>A text can be shown as a QR code or read aloud.</li><li>Password generator.</li><li>Copies marked secret by a password manager are not recorded; history stays in <code>%APPDATA%\\NeuraDesk</code>.</li></ul>`],
["notes", "Notes", "notes", `<p>Your notes, sorted with <code>#tags</code>.</p><ul><li><b>Write</b>: bold, italic, strike, highlight, code, checkbox, colour; <kbd>Ctrl</kbd>+<kbd>Enter</kbd> adds the note. Pasting works too.</li><li><b>Find</b>: search, "Pinned", "Archive" and "To do" filters, activity calendar.</li><li><b>Go back</b>: undo and redo (<kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd>).</li><li><b>Exchange</b>: import Markdown or text, export all as ZIP, optional sync between computers (NDNT1 code).</li><li>A note can carry an alarm or reminder, shown in the top bar.</li></ul>`],
["agenda", "Agenda", "agenda", `<p>A personal or shared agenda.</p><ul><li><b>Views</b>: month, week, day, upcoming; memos; several calendars.</li><li><b>Quick add</b>: type a French phrase such as "Dentiste demain 15h" then <kbd>Enter</kbd>.</li><li><b>Events</b> can have comments.</li><li><b>Files</b>: <code>.ics</code> import and export.</li><li><b>Sharing</b>: create a shared agenda, invite with an NDAG1 code, join. See "Tailscale" in the Help tab.</li></ul>`],
["calendar", "Calendar and name days", "calendar-applet", `<p>Calendar with the day's feasts and saints, feast search, birthdays and your own dates with reminders.</p>`],
["minuteur", "Timer", "minuteur", `<p>Five tabs.</p><ul><li><b>Countdowns</b>: ready durations (1 to 30 min) or your own, optional name, choice of sound; "Repeat in 5 min".</li><li><b>Stopwatch</b> with laps.</li><li><b>Alarms</b>.</li><li><b>Pomodoro</b> with adjustable work and break times.</li><li><b>Days</b> until a date.</li></ul><p>A running countdown shows in the top bar.</p>`],
["meteo", "Weather", "meteo", `<p>Type a town: next 24 hours and coming days, rain radar, wind, storm and snow maps (wheel: zoom, drag: move).</p>`],
["rss", "RSS feeds", "rss", `<p>Subscriptions, articles and reading in three columns (RSS, Atom, JSON Feed), folders, OPML, full text, quick or local-AI summaries, sync and reading on your phone. Keys: <code>j k o m s z t u r a /</code>.</p>`],
["calculatrice", "Calculator", "calculatrice", `<p>Calculation and curves.</p><ul><li><b>Calculation</b>: type at the keyboard, reuse history with a click, constants, functions and variables.</li><li>Degrees, radians, grads or turns; automatic, scientific or engineering notation; 6 to 100 significant digits.</li><li>Integer results in decimal, hexadecimal, octal or binary.</li><li><b>Curves</b>: plot functions, recentre, choose the background.</li></ul>`],
["equations", "Equations", "equations", `<p>Equation editor with a palette and LaTeX code. Copy or save as PNG, SVG, LaTeX or MathML (Word), and plot it when it is a function of x.</p>`],
["etagere", "File shelf", null, `<p>Drop files or folders on the icon or in the window, then drag them to a folder or an app, one by one or all together. The shelf only remembers where they are: they are never moved or deleted.</p>`],
["couleurs", "Colour picker", "couleurs", `<p>Eyedropper and swatches, palettes to save, export and import (<code>%APPDATA%\\NeuraDesk\\palettes\\</code>).</p>`],
["caracteres", "Special characters", "caracteres", `<p>Pick a character: it is typed into the program you are working in.</p>`],
["kaomoji", "Kaomojis", "kaomoji", `<p>Kaomojis by category, plus your own.</p>`],
["phonetique", "Phonetic symbols", "phonetique", `<p>The phonetic alphabet, with words and sounds you can hear. Listening needs a voice installed for the language: the window offers to install it.</p>`],
["maths", "Technical symbols", "maths", `<p>Mathematical and technical symbols, one click to insert.</p>`],
["lecteur", "Book reader", "lecteur", `<p>EPUB, MOBI/AZW3, FB2, CBZ and PDF books.</p><ul><li>Resume where you left off, table of contents, folders for your books.</li><li>Text size, pages or scrolling, light, sepia or dark theme.</li><li>Bookmarks, highlights in four colours and notes.</li><li>Read aloud from a point or a selection; sync with the server.</li></ul>`],
["lecture-vocale", "Read aloud", "r-lecture", `<p>Reads notifications, copied text, notes or pasted text with a voice installed from Settings; MP3 export. <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>L</kbd> reads the selection. Nothing is sent online.</p>`],
]],
["Images, screen and documents", [
["capture", "Screenshot", null, `<p>Take a picture of the screen.</p><ul><li><b>Click</b>: the interface hides, then you choose what to capture (or a webcam).</li><li><b>Right-click</b>: bars stay, so you can capture them.</li><li><kbd>Ctrl</kbd>+<b>right-click</b>: select an area on a frozen image, then the editor.</li><li>Drag the preview into an e-mail or chat: it arrives as PNG.</li></ul>`],
["enregistrer", "Recorder (screen, webcam, mic)", "enregistrer", `<p>Record the screen, a webcam or a microphone, depending on detected devices (refresh button).</p><ul><li><b>Click</b>: the interface hides; <b>right-click</b>: it stays.</li><li>A light in the top bar shows the duration while recording.</li><li>Recording uses GStreamer: if it is missing, the window says so and gives the install command.</li></ul>`],
["editeur-image", "Image editor", "editeur-image", `<p>Retouch and annotate a picture.</p><ul><li><b>Open</b> a file (<kbd>Ctrl</kbd>+<kbd>O</kbd>) or paste (<kbd>Ctrl</kbd>+<kbd>V</kbd>); captures open here too.</li><li><b>Draw</b>: annotations, shapes, text, layers, undo and redo.</li><li><b>Mask</b> private information found in the text (e-mail addresses, phone numbers, IBANs, bank cards, French social security numbers, API keys, and your own words); detection helps but guarantees nothing: check before sending, with a button or automatically when a capture opens (Settings).</li><li><b>Text</b>: recognition with NAPS2 or the Windows engine.</li><li><b>Sticker</b>: cuts out the subject with a local model.</li><li><b>Output</b>: PNG (<kbd>Ctrl</kbd>+<kbd>S</kbd>), JPG, GIMP and Photoshop formats, pin on screen, open elsewhere or publish to your chosen host.</li></ul>`],
["scanner", "Scanner", "scanner", `<p>Scan with NAPS2, which must be installed.</p><ul><li>"Scan a page" as often as needed, then "Finish" or "Save as".</li><li>View, zoom, rotate, detach a page.</li><li>OCR with two engines you can compare; text layer in the PDF.</li><li>Settings: profile, source, resolution, colour, page size, deskew, destination folder.</li></ul>`],
["ascii", "ASCII art", "ascii", `<p>Turns a picture or video into characters; copy, text, web page, PNG or video.</p>`],
["image-epinglee", "Pinned images", null, `<p>A picture placed on screen: wheel for size, <kbd>Ctrl</kbd>+wheel for opacity.</p>`],
["visionneuse", "File viewer", "visionneuse", `<p>Shows a text file or a picture in a resizable, pinnable window, up to four at once.</p>`],
]],
["System and network", [
["alimentation", "Power", null, `<p>Lock, sleep, restart, shut down, sign out, power mode, "Keep awake" (1 h, 2 h or no limit), brightness of supported screens, settings and quit NeuraDesk.</p>`],
["son", "Sound", "son", `<p>Volume and mute for output and microphone, device choice, per-application volume. Right-click: Windows sound settings.</p>`],
["voicemeeter", "Voicemeeter", "voicemeeter", `<p>A dedicated panel when Voicemeeter is installed.</p>`],
["reseau", "Network and Wi-Fi", "reseau", `<p>Wired, Wi-Fi and Bluetooth, networks in range and connection; "Saved networks" copies a password (kept out of clipboard history) or forgets a network.</p>`],
["dns", "Network settings", "dns", `<p>Windows network settings, per adapter (wired, Wi-Fi, Bluetooth).</p><ul><li><b>DNS</b>: encrypted presets (DNS over HTTPS) or custom addresses.</li><li><b>IP address</b>: IPv4 and IPv6, automatic (DHCP) or manual.</li><li><b>Proxy</b>, <b>MAC address</b> and advanced settings.</li><li>For a local DNS server and filtering, see Unbound and Zen in the Help tab.</li></ul>`],
["terminal", "Terminal", "terminal", `<p>Consoles in a panel.</p><ul><li>PowerShell 7, Windows PowerShell or Command Prompt, each also as administrator (shield icon).</li><li>Tabs and split panes; hiding the panel keeps shells running.</li><li>Right-click: menu; <kbd>Ctrl</kbd>+right-click: this terminal's colour.</li><li>Font and texture can be set.</li></ul>`],
["ssh", "SSH servers", "ssh", `<p>Your servers one click away.</p><ul><li>Add a server: name, address, port, user, password or private key.</li><li>A click opens the connection in a new tab; an SFTP pane transfers files.</li><li>Optional server sync: passwords and keys stay on this PC.</li></ul>`],
["ftp", "FTP client", "ftp", `<p>Two panes: the server on one side, "this PC" on the other.</p><ul><li>Saved servers; plain FTP or explicit FTPS, with an option for self-signed certificates.</li><li>Browse, download, upload with progress, create folders, rename, delete.</li></ul>`],
["surveillance", "Monitoring", "surveillance", `<p>Know whether your machines and sites answer.</p><ul><li>Add a target (IP, name or <code>https://</code>): ping every minute, plus a web check with "HTTP". SSH servers can be imported.</li><li>History over 1 h, 24 h, 7 d, 30 d or 1 year; alerts; "Check now".</li><li>Tools: traceroute, DNS, ports, HTTPS certificate, IPv4 / IPv6.</li><li>Optional target sync.</li></ul>`],
["moniteur", "System monitor", "moniteur", `<p>CPU, memory, graphics card and disks, over 5 min to 7 days. CPU temperature with PawnIO.</p>`],
["taches", "Task manager", "taches", `<p>Processes with CPU, memory and threads; sort, filter, "End" with confirmation (critical processes are refused).</p>`],
["automatisations", "Automations", "automatisations", `<p>"<b>When</b> this happens, <b>if</b> that is true, <b>then</b> do this".</p><ul><li><b>When</b>: a time and days, NeuraDesk start, a program opening or closing.</li><li><b>If</b> (optional): time range, days, a running program.</li><li><b>Then</b>: launch a program, file, address, command or script; theme, night light, notification, hide the interface.</li><li><b>Scripts</b> (.sh, .ps1, .bat, .cmd, .py, .vbs): create, sort, run, with the chosen interpreter and a log. A script received from the server must be approved before it can run.</li></ul>`],
["remappage", "Key remapping", "r-remappage", `<p>A key or mouse button produces something else: sequences, dual role, layers, per program. Off by default; <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>Esc</kbd> stops everything. Details in the Help tab.</p>`],
]],
["Customise", [
["reglages", "Settings", "settings", `<p>Almost everything is set here, with search and a tab per secondary screen: colours, sizes, styles, fonts, widgets, notifications, performance, configuration backup.</p>`],
["textures", "Textures", "textures", `<p>Textures for the interface and terminals: pattern settings, library, <code>.ndtexture</code> import and export.</p>`],
["shaders", "Shader editor", "shaders", `<p>Write the animated background pattern of the bars, compiled and drawn live.</p>`],
["lueurs", "Glows", "lueurs", `<p>Coloured glows around the screen: position, opacity, rotation, saved effects.</p>`],
["theme", "Theme, night light, lock", null, `<p>One-click applets: light/dark theme, night light, lock, printers, Windows updates and properties, magnifier, narrator, on-screen keyboard.</p>`],
["raccourcis-windows", "Windows shortcuts", null, `<p>Icons that open Windows tools directly: Device Manager, display settings, optional features, Event Viewer, as well as system properties, updates and printers.</p>`],
["mascotte", "Mascots and animations", "r-mascotte", `<p>On-screen companions, set in Settings ▸ Mascot (the applet turns them on or off).</p><ul><li>The mascot on the chosen screen, at the size you want.</li><li>Insects (flies, mosquitoes, butterflies), enabled one by one.</li><li>When the computer is idle, as options: a super-hero passing by, a climber going up.</li></ul>`],
["notifications-doc", "Notifications", "r-notifications", `<p>Windows notifications shown in a banner and history; sign-in codes to copy (off by default); administrator prompts shown right away.</p>`],
["ecrans", "Screens and windows", null, `<p>Each screen has its own bars and sizes. Optional full screen inside the central area, screen time per program (off by default), update from the logo menu.</p>`],
]],
["Games", [
["jeu2048", "2048", "jeu2048", `<p>Arrows, Z Q S D or drag; "Undo" goes back one move.</p>`],
["cinq_ou_plus", "Five or More", "cinq_ou_plus", `<p>Move a ball to a reachable free cell and line up five.</p>`],
["quadrapassel", "Quadrapassel", "quadrapassel", `<p>Falling pieces: <kbd>←</kbd><kbd>→</kbd> move, <kbd>↑</kbd> rotate, <kbd>↓</kbd> down, <kbd>Space</kbd> drop.</p>`],
["lightsoff", "Lights Off", "lightsoff", `<p>A click toggles a light and its four neighbours: turn them all off.</p>`],
["reversi", "Reversi", "reversi", `<p>Trap the opponent's discs to flip them; three levels.</p>`],
["bovo", "Bovo", "bovo", `<p>Line up five stones (you play black); three levels.</p>`],
["patience", "Patience", "patience", `<p>Klondike and other solitaires, with undo; double-click: to foundations.</p>`],
]],
];
