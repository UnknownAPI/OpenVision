# ADR 0011 — Image previews over a custom URI scheme, by handle

Status: accepted (2026-12-08)

## Context

Invariant 6: images never pass through JSON. The editor must still show
them. Tauri's normal command channel serializes results as JSON; a megapixel
image as a JSON number array or Base64 string is slow and memory hungry.

## Alternatives

1. Base64 in the command result. Rejected by the invariant.
2. Tauri raw IPC responses (`tauri::ipc::Response`) returning an
   `ArrayBuffer` from a command.
3. A custom URI scheme served by the shell, fetched by URL.
4. Write image files to a temporary directory and load them through the
   asset protocol. Needs file-system scope and cleanup of files.
5. Shared memory or a local socket. More machinery than a preview needs.

What to send: (a) an encoded image (PNG) for an `<img>` element, or (b) raw
pixels for a canvas.

## Decision

Option 3 with (b). Run results carry `ImageInfo { handle, width, height,
format }`. The frontend fetches `ovimage://localhost/<handle>?max=<pixels>`
and receives a 24-byte header (magic, version, preview size, source size)
followed by RGBA8, which it copies into an `ImageData`.

Encoding lives in `ov-session` (`encode_preview`), not in the shell, so it is
tested headlessly and reusable. The shell only maps a request to it and
answers 404 for stale handles.

Handles belong to a run: the store is cleared when the next run finishes or
the document changes, and handle numbers are never reused, so a stale handle
is an error rather than a different image.

Raw RGBA rather than PNG because the viewer needs pixel access anyway (pixel
inspection, nearest-neighbour magnification), compression would cost more
than a local transfer saves, and there is nothing to decode.

A URL rather than a raw IPC command because a URL is independent of the IPC
mechanism, can be requested with a size parameter and observed in the
network tools, and would work unchanged against an HTTP server if a
browser-based frontend appears.

## Consequences

- No pixel data in any JSON message; verified in the end-to-end test by
  content type and exact byte length.
- Memory is bounded by the images of one run. Previews are capped at 4096
  pixels on the longer edge by integer subsampling; the header keeps the
  source size.
- One extra request per displayed image, made only for the image on screen.
- The frontend holds an `ImageData` copy of the preview (4 bytes per pixel).

## Open questions

- Tiled or region requests for images far larger than the screen: decided
  in [ADR 0027](0027-viewer-rendering.md).
- 16-bit and floating-point images need a windowing (level/range) step.
- Streaming previews while a run is in progress.
