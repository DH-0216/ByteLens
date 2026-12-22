# Network: grouped connections and data used per app

## Why
See which app is using data, without scrolling past one row per connection.

## Goals
- Connections tab: one row per app, with an arrow that expands its connections.
- Download and Upload columns on the Connections and By app tabs. The app row shows the app total.
  An expanded row shows that connection's bytes.

## Not in scope
- Usage from before ByteLens started, or saved between runs (the empty History tab is removed).

## Approaches
1. **Event tracing (ETW), picked.** Counts TCP and UDP per process and per connection. Needs
   admin and more code.
2. Per-connection TCP statistics. Less code and also needs admin, but misses UDP (most of a
   browser's video traffic) and the last bytes of short connections.

## Design
- New `features/network/traffic.rs`: a real-time ETW session on the
  `Microsoft-Windows-Kernel-Network` provider. It sums send and receive bytes (TCP and UDP,
  IPv4 and IPv6) per app name and per (process id, local address, remote address).
- The session has a fixed name. ByteLens stops it on exit, and stops a leftover one before
  starting, so a crash cannot leave sessions piling up.
- Counting starts on the first visit to the Network page, like the speed chart.
- Loopback traffic is not counted.
- Connections tab: app rows are sorted by name so they do not move while being clicked.
  All rows start collapsed. A filter match on an address shows that app with only the
  matching connections.
- By app tab: sorted by total bytes, and includes apps that used data but have no open
  connection now.
- An app's total can exceed the sum of its listed connections (UDP and closed connections).
- Without admin, grouping works, the new columns show "—", and a "Restart as admin" button
  is shown. The elevated copy opens on the Network page.
- If the trace cannot start, the page shows the error and the columns show "—".
- Nothing is sent or changed on the system apart from the temporary trace session. The
  sidebar's "Read-only · Local" note is removed.

## Left to the builder
Column widths, and how the event fields are decoded (verified by a test that sends a known
number of bytes, run as admin).
