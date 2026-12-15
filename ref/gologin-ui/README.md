# GoLogin UI reference (from the internet)

Downloaded from the Proxyway review of GoLogin (2023 screenshots of the web app):

- <https://proxyway.com/reviews/gologin>
- `profile-summary.png` — Edit Browser Profile page (green top bar, light theme,
  left form with tab row Overview/Proxy/Timezone/Extensions/WebRTC/Geolocation/
  Advanced, right-hand **Profile Summary** card listing every fingerprint field
  as label: value, Save/Cancel pinned bottom-left).
- `gologin-profile-management-options.png` — **Browser Profiles** table list:
  folder tabs (All/Test/...), a bulk action bar (Share Profiles, Add to Folder,
  Edit extensions, Clone, Edit tags, Update fingerprint, Export, Proxy, Delete,
  Stop profiles), then a sortable table with columns Name (+OS icons), Run
  button, Status (dot + "ready"), Notes, Tags, Last Update, Last Launch, Created,
  Sharing, Proxy Type (http • US / GoLogin • US).
- `gologin-profile-parameters.png` — the same table with the row's ⋮ menu open:
  Pin, Settings, Clone, Sharing, Folders, Cookies, History, Copy ID, Delete.
- `gologin-profile-permissions.png` — profile permissions/parameters detail view.

## What they do better than our current window

1. **Table density**: one row per profile with columns (status, tags, last
   launch, created, proxy country) instead of a two-line sidebar card.
2. **Per-row Run** button and an inline ⋮ menu, no need to select a profile first.
3. **Bulk toolbar** acting on checkboxes (we have the checkboxes but the actions
   sit in the top bar).
4. **Profile Summary** card next to the editor: the whole fingerprint as a
   labelled list at a glance (we show a chip row now, not the full list).
5. **Folder tabs** across the top of the list (we have a dropdown filter only).
6. **OS icons** beside each name (Windows/Android/macOS) — we show an engine
   label instead.
7. **Proxy Type column** with country (http • US) — we don't surface the pool
   country in the list.
8. **Save / Cancel sticky footer** in the editor — ours saves on change.

## What ours does that they don't

- dark theme, wanted-state dots for running/crashed, engine badge, fingerprint
  chips, accent primary action, an inline error bar with copyable details.
