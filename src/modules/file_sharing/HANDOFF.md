# Public File Sharing handoff to the remaining milestones

- **Computation (milestone 21)** needs nothing from File Sharing; a share ID could name program inputs, retrieved with
  `download::fetch` and verified by the manifest.
- **Node API (milestone 22)** can expose these operations to local clients: the `files-*` control commands map to share,
  withdraw, publish, catalog, manifest and download with explicit spending bounds, and `download::Pieces` and
  `download::extract` already separate verified content from a destination path. A client API should stream verified file
  bytes instead of asking the node to write paths.
- **Full-feature PoC (milestone 23)** should restore shares on replacement hardware from retained catalog IDs, add crash
  injection around the share and piece stores (writes are atomic per share and per piece) and cross-check manifests with an
  independent encoder (the pinned vector already matches).

Open points: automatic republication of share records before expiry; faster transfers (each request is copied and hashed
several times through Services, Peer Protocol and the journals; streaming bodies would remove most of it); background
downloads that survive the control command and a node restart (today a download stops when the node stops and resumes when
run again).
