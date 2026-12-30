# App map

All in `src/app.rs`.

| Region | Where | Code |
|---|---|---|
| Sidebar | Left, 232 px; 56 px with dots only under 760 px | `sidebar` |
| New session button | Top of the sidebar, `Ctrl+T` | `sidebar` |
| Session rows | Sidebar; end button on hover | `sidebar`, `status` |
| Settings button | Bottom of the sidebar, `Ctrl+,` | `sidebar` |
| Title bar | Page title, address, Take control, side panel toggle | `center` |
| Approval and takeover card | Under the title bar | `cards` |
| Live view | Center | `center` |
| Activity and Flows | Right, 300 px; below the view under 960 px | `activity`, `flow_list` |
| Open a site, connect an agent | Center, when there is no session or after New session | `welcome`, `command` |
| Settings page | Center | `settings_page`, `site_list` |
| Error message | Bottom center, 7 seconds | `ui` |

Shared parts: `button_at`, `icon_at`, `switch`, `field`, `empty`. Spacing and colors are constants at the top of the file.
