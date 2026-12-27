# pdfview Architecture

## 1. Overview
`pdfview` is a minimalistic, fast, low-RAM desktop PDF reader for Linux written in Rust, utilizing `pdfium-render` dynamically bound to Google Pdfium (`libpdfium.so`) and `eframe`/`egui` with the `glow` backend.

---

## 2. Thread Model & Channel Protocol

### Single Worker Invariant
Pdfium is strictly single-threaded. Per design rule:
* **The UI thread never calls Pdfium** and never blocks (no disk I/O, no channel blocking, no sleeps).
* **Pdfium runs exclusively on one worker thread** (`pdfview-worker`).
* A single `Pdfium` instance is initialized on the worker thread and leaked (`Box::leak`) to provide a `'static` reference, enabling `PdfDocument<'static>` handles to live in a `HashMap<DocId, PdfDocument<'static>>`.

```
+-------------------------------------------------------------+
|                          UI Thread                          |
|  - eframe / egui event loop                                 |
|  - Virtualized layout, texture cache (LRU 150 MB cap)       |
|  - Canonical <-> Screen coordinate projection (PageTransform) |
+-------------------------------------------------------------+
         |                                           ^
         | Command (unbounded channel)               | Event (unbounded channel)
         v                                           | + ctx.request_repaint()
+-------------------------------------------------------------+
|                        Worker Thread                        |
|  - Single owner of Pdfium instance and PdfDocument handles   |
|  - Late-bound libpdfium.so                                  |
|  - Serves Render, Outline, Search, PageText, Export jobs    |
|  - Page-by-page chunking with cancellation & priority       |
+-------------------------------------------------------------+
```

### Channel Protocol
* **UI → Worker (`Command`)**:
  * `Open { doc_id, path, password }`: Stream-loads PDF via `load_pdf_from_file` and returns page count and canonical page dimensions, or `PasswordRequired`.
  * `Thumbnail { key, path }`: Renders a 200 px first-page preview for the New Tab page. Runs only when the worker has nothing else to do.
  * `Close { doc_id }`: Drops document handle.
  * `Render { doc_id, page, width_px, rotation, generation, priority }`: Renders page bitmap.
  * `Outline { doc_id }`: Fetches bookmark/outline hierarchy.
  * `PageText { doc_id, page }`: Extracts character bounding boxes in canonical coordinates.
  * `Search { doc_id, query_id, query }`: Chunked per-page text search.
  * `SyncAnnotations { doc_id, pages, highlights }`: Rewrites `/Highlight` and `/Ink` annotations on the listed pages only.
  * `SaveDoc { doc_id, path, highlights }`: Embeds ISO 32000 `/Highlight` & `/Ink` annotations and atomically saves PDF via temporary file + rename.
  * `Export { ... }`: Exports annotated PDF.
  * `Shutdown`: Exits worker loop cleanly.

* **Worker → UI (`Event`)**:
  * `PdfiumReady` / `PdfiumError(String)`
  * `Opened { doc_id, page_count, page_sizes, annotations }`
  * `PasswordRequired { doc_id }` / `ThumbnailReady { key, image }`
  * `Rendered { doc_id, page, width_px, rotation, generation, image }`
  * `OutlineResult { doc_id, items }`
  * `PageTextResult { doc_id, page, chars, lines }`
  * `SearchResults { doc_id, query_id, page, matches, done }`
  * `Saved { doc_id, success, error }`
  * `ExportResult { ... }`

* **Repaint Notification**: After sending any event, the worker invokes `ctx.request_repaint()` to wake the UI thread.
* **Generation Counter**: Every `Render` request carries an incrementing `generation` ID bumped whenever zoom, scroll, or rotation changes. The worker drops stale generation requests, and the UI discards late-arriving stale results.

---

## 3. Dynamic Library Binding Search Order

At startup, the worker thread attempts to load `libpdfium.so` dynamically in the following strict order:
1. Directory containing the executable (`<exe_dir>/libpdfium.so`)
2. `<exe_dir>/lib/libpdfium.so`
3. `./lib/libpdfium.so` (project-local directory)
4. Operating system shared library paths (`Pdfium::bind_to_system_library()`)

If all fail, the worker sends `Event::PdfiumError` with the exact searched paths and a guide to run `scripts/setup_pdfium.sh`.

---

## 4. Coordinate System & Transformations

### Canonical Coordinate Space
* **Definition**: Points ($1/72$ inch), origin at **top-left**, unrotated page ($0^\circ$).
* **Conversion Boundary**: Pdfium's native coordinate space has origin at the bottom-left. Coordinates are converted **once**, at the worker boundary, into canonical space.
* **Storage Invariant**: All stored geometries (search results, character bounding boxes, highlights, text boxes) are stored strictly in canonical space.

### View Projection (`PageTransform`)
* Zoom and rotation ($0^\circ, 90^\circ, 180^\circ, 270^\circ$) are purely view-time projections.
* `PageTransform` maps `canonical_point <-> screen_point` using zoom, rotation, page size, and viewport offset.
* Every draw call and hit-test passes through `PageTransform`.

---

## 5. Rendering Pipeline & Texture Cache
* **Virtualization**: Layout is calculated upfront using page sizes returned at open. Only pages intersecting the viewport plus 1 page of prefetch above/below are rendered and drawn.
* **Zoom Anchoring**: `zoomed_scroll_offset` keeps the spot under the pointer still, horizontally and vertically. It tracks the spot on its page, because gaps and margins do not scale.
* **Sharp Rendering & GPU Fallbacks**: Visible pages are requested at exact device pixel resolution (`sharp_width`) with top priority (`priority: 1`), rendering in ~30ms directly from PDFium without initial low-res blurriness. During active zooming or annotation updates, existing cached textures serve as GPU-filtered bilinear fallbacks until the new sharp texture finishes rendering, preventing white flashes or blur lockups.
* **Worker Command Scheduling**: The background worker thread prunes stale generation requests upon receiving new zoom/scroll commands and prioritizes visible page renders before prefetch tasks.
* **Texture Limits**: Maximum texture side is capped at 6144 px.
* **LRU Cache (`cache.rs`)**: Keyed by `(doc_id, page, width_px, rotation)` with a hard **150 MB** memory cap and generation tracking (`CachedTexture.generation`). When an annotation is added/erased or zoom changes, generation is bumped and the previous texture is painted as a seamless fallback while PDFium generates the new texture with native `FXDIB_BLEND_MULTIPLY` blending. Inactive tabs keep their textures within the same cap, and `carry_forward` keeps unchanged pages valid across edits and tab switches; closing a tab sends `Command::Close` and immediately purges all associated textures.

---

## 6. Module Structure

```
src/
  main.rs          eframe application entry point and CLI arg parsing
  app.rs           Main application state, event drain, top-level update loop
  cache.rs         LRU texture cache (150 MB cap) and LRU PageTextCache (32 pages cap)
  annotations.rs   Highlight and TextBox data structures, hit-testing, sidecar JSON
  export.rs        PDF annotation export writer
  settings.rs      Settings persistence (settings.toml)
  pdf/
    mod.rs         PDF module exports
    worker.rs      Dedicated background Pdfium worker thread
    types.rs       Command and Event definitions
    transform.rs   Canonical <-> screen coordinate transforms (PageTransform)
  platform/
    mod.rs         Platform-specific abstractions
    memory.rs      Gives freed memory back to the system (malloc_trim)
    dialog.rs      Native file chooser (one or several files)
    update.rs      Background check for a newer GitHub release (can be turned off)
    ipc.rs         Single-instance Unix domain socket IPC listener and client
    wayland.rs     Native Wayland touchpad pinch gesture listener (zwp_pointer_gestures_v1)
  ui/
    mod.rs         UI components export
    tabbar.rs      Document tabs and Settings tab navigation
    about.rs       About box
    text_box_bar.rs Size, color, delete and done buttons next to a text box
    recents.rs     New Tab page: last 10 documents, starred, search, list or grid
    pathbar.rs     Collapsible path input and open bar
    toolbar.rs     Page controls, zoom, rotation, tools, settings
    sidebar_toc.rs Table of contents outline tree
    findbar.rs     In-document search bar
    viewer.rs      Continuous virtualized page viewer
    settings_tab.rs Preferences page; changes apply and save at once
scripts/
  setup_pdfium.sh  Automated downloader for prebuilt libpdfium.so
ARCHITECTURE.md    System architecture documentation
PROGRESS.md        Milestone checklist and verification status
```

---

## 7. Single-Instance IPC Architecture (`src/platform/ipc.rs`)
* **Socket Path**: Unix domain socket at `$XDG_RUNTIME_DIR/verso-reader.sock` (fallback: `/tmp/verso-reader-<uid>.sock`).
* **CLI Interception**: On launch, `main.rs` inspects whether an IPC socket is actively listening:
  - If file paths are provided: sends `OPEN <canonical_path>` for each.
  - If no path is provided: sends `FOCUS`.
  - If the socket responds with `OK`, the secondary process exits immediately (`0`), handing off the request to the active instance.
  - If `ConnectionRefused` occurs, the stale socket file is unlinked automatically, allowing the current process to claim server ownership.
* **Server Lifecycle**:
  - The background IPC thread runs an accept loop on the socket, forwarding incoming `IpcMessage::Open(PathBuf)` and `IpcMessage::Focus` commands to the UI thread over a crossbeam channel.
  - On shutdown, `IpcServer::drop` automatically unlinks the socket file.
* **Window Activation & Tab Management**:
  - When an `Open` message arrives, the UI checks if the document is already open in an existing tab. If so, it switches focus to that tab; otherwise, it opens the file in a new tab (or reuses the default empty tab).
  - The application requests OS window focus using `egui::ViewportCommand::Focus`, `egui::ViewportCommand::Minimized(false)`, and `egui::ViewportCommand::RequestUserAttention(Critical)`.

---

## 8. In-PDF Hyperlinks & URL Actions
* **Link Extraction (`pdf/worker.rs`)**:
  - Worker queries both `page.links()` and `page.annotations()` during text extraction.
  - Resolves internal destinations (`XYZ`, `Fit`, page index) and external URI actions (`http`, `https`, `mailto`).
  - Converts link bounding boxes into canonical coordinate space (`PageLink { rect, target }`) and caches them inside `PageTextData`.
* **Interaction & Tooltips (`ui/viewer.rs`)**:
  - When the pointer hovers over a link, the cursor transforms into `CursorIcon::PointingHand`.
  - Tooltips display destination details: `"Go to page N"` for internal document jumps, or the full URL for external web links.
  - **Click vs. Drag Differentiation**: A primary mouse click executes the link action (`ViewerAction::JumpToPage` or `ViewerAction::OpenUrl`), while mouse drag gestures seamlessly transition into text selection without activating the link.
  - Internal page jumps are recorded in the tab's navigation history, allowing instant backward and forward traversal via `Alt+Left` / `Alt+Right`. External URLs open in the default web browser via `ctx.open_url`.

---

## 9. Annotation Storage & Lifecycle
* **Storage Invariant**: Annotations (`Highlight`, `TextBox`) are stored strictly in canonical coordinates (points, unrotated, origin top-left).
* **Storage Path**: Persisted as JSON in `~/.local/share/pdfview/annotations/<blake3(abs path + file size)>.json`.
* **Direct PDF Embedding (`Ctrl+S`)**: Native ISO 32000 `/Highlight`, `/Ink`, and `/Stamp` (text box) annotations are embedded directly into the document using an atomic temporary-file-and-rename pipeline that streams to disk instead of building the whole file in memory, enabling seamless viewing across Microsoft Edge, Chrome, and Adobe Acrobat.
* **Document Persistence & Lifecycle**:
  - When opening a document, annotations are extracted directly from the PDF file (`extract_annotations_from_doc`).
  - The worker reads each document's pages in the background and sends `AnnotationsReady` when done. It never rewrites a page before reading it, and a save requested earlier waits for that event.
  - Closing with unsaved annotations asks first. "Save" closes only after `Event::Saved` succeeds; failures keep the tab open and show the error.
  - The JSON sidecar only carries unsaved work (a detached tab or a failed save). It is restored as unsaved changes if newer than the PDF, and deleted once saved or discarded.
  - Pressing `Ctrl+S` or clicking Save embeds all annotations into the PDF file.
* **Undo / Redo**: Bounded per-tab undo/redo stack (`UndoStack`, max 50 actions) for highlights and text boxes (`Add`, `Delete`, `Modify`), bound to `Ctrl+Z` and `Ctrl+Y` / `Ctrl+Shift+Z`.
* **Hit-Testing & Interaction Tools**:
  - **Highlighter**: Dragging over text creates line-height-adjusted highlight rectangles (`adjust_rect_thickness`), centering the band vertically on lines. Dragging in whitespace or margins creates freehand ink strokes. Drawn with native PDFium `FXDIB_BLEND_MULTIPLY` blending.
  - **Text Tool**: Clicking a page starts a text box; clicking existing text edits it, and dragging it or its outline moves it. Clicking away, `Esc` or closing the tab keeps the text, and only the next click starts another box. `text_box_bar.rs` shows size, color, delete and done next to the box. The editor uses the same layout as the finished text, so nothing shifts.
  - **Text Box Resizing**: Selected and actively editing text boxes feature a grip on the right edge. Hovering displays `CursorIcon::ResizeHorizontal`; dragging resizes box width (clamped $\ge 40\text{ pt}$) with dynamic multiline text reflow and wrapping; mouse release pushes an undoable `ModifyTextBox` action.
  - **Settings**: Active highlighter color/thickness, text font size, text color, and touchpad/mouse wheel multipliers persist in `~/.config/pdfview/settings.toml`.

---

## 10. External Annotation Rendering & Solid Block Elimination
* **Problem Solved**: External PDF editors (Adobe Acrobat, Microsoft Edge, Xournal++) write `/FreeText`, `/Text` (sticky notes), and `/Popup` annotations with appearance streams or default background fills. When `render_annotations(true)` is enabled in PDFium, PDFium burns opaque rectangular black or yellow boxes into the page bitmap, while egui simultaneously draws the text on top.
* **Extraction & Clean In-Memory State**:
  - `extract_annotations_from_page` in `src/pdf/worker.rs` extracts all text content, geometry, font size, and color into canonical `TextBox` models.
  - Immediately following extraction, `/FreeText`, `/Text`, and associated `/Popup` annotations are deleted from the in-memory `PdfPage` (`annots.delete_annotation(annot)`).
  - In `Command::Render`, a safety check purges any remaining solid-block annotations before `page.render_with_config`, guaranteeing that visible pages never render with opaque backgrounds regardless of prefetch or race timing.
* **Transparent egui Text Layering**:
  - Text annotations are rendered exclusively through egui's galley layout engine with transparent backgrounds and the exact author-selected font colors.
  - Native save (`Command::SaveDoc`) writes each text box as a `/Stamp` whose appearance holds real text objects, because PDFium cannot give a `/FreeText` an appearance and other apps then draw a filled box. The `VersoReader:size=` creator marks these stamps so they are read back as text boxes; stamps from other apps are left alone. Saving cleans the in-memory document immediately after saving.

---

## 11. Dormant Tab Memory Optimization
* **Inactivity Tracking**:
  - Each `PdfTab` tracks `last_accessed: Instant` and `is_dormant: bool`.
  - The UI check loop (`check_dormant_tabs`) monitors background tabs. Any tab inactive for $> 5\text{ minutes}$ ($300\text{ seconds}$) is transitioned to dormant state, unless it has unsaved changes or a save in progress. When less than 10% of system memory is available, the limit drops to 10 seconds. Choosing "never" turns both off.
* **Three-Tier Resource Deallocation**:
  1. **OpenGL Texture Cache**: Purges all GPU texture handles (`cache.clear_doc(doc_id)`).
  2. **Page Text Cache**: Drops extracted character bounding boxes (`text_cache.clear_doc(doc_id)`).
  3. **Worker Pdfium Document**: Dispatches `Command::UnloadDoc { doc_id }`, which drops the `PdfDocument` handle and releases C++ font tables and page buffers.
* **Returning Memory**: glibc keeps freed blocks inside the process, so unloading alone does not lower memory use. The worker calls `platform::memory::release_unused` once it has been idle for 2 seconds after any work.
* **Minimal Memory Footprint & Seamless Wakeup**:
  - Dormant tabs retain only ~1 KB of tab metadata in RAM (path, page count, scroll offset, zoom, rotation, annotations, nav history).
  - In the tab bar, dormant tabs display italicized titles and a sleeping tooltip: `"Sleeping tab to save memory — click to wake"`.
  - Clicking a dormant tab awakens it instantly: `ensure_active_tab_awake` reloads the PDF on the worker thread ($< 30\text{ ms}$) and synchronizes any unsaved annotations without viewport jump or flickering.

