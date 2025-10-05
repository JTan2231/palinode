Thread: S2 — RootFS Template & Verification (depends on SNAPSHOT time T)

Goal
Provide deterministic root filesystem preparation from verified images with optional overlays to enable basic tooling inside the sandbox.

Product-Level Acceptance Criteria
- Images stored at /var/lib/sandbox-images/<tag>.tar.gz with a companion <tag>.sha256 file.
- prepare_rootfs(tag) verifies sha-256 strictly and refuses to proceed on mismatch.
- Prepared runtime rootfs lives on tmpfs or overlay mount, created fresh per sandbox.
- Overlay hooks: optional injection of overlay directories from /opt/sandbox/overlays/<tag>/ applied deterministically.
- seal_rootfs step ensures no setuid bits, no device nodes except whitelisted ones, and sets immutable flags where applicable (within mount constraints).

Pointer-Level Anchors
- Module: src/rootfs.rs (new) exporting prepare_rootfs(tag, sandbox_id) -> PreparedRoot.
- Uses tar extraction and minimal filtering; leave implementation details open.

Trade Space
- BusyBox/Alpine base; we will start with BusyBox static rootfs for footprint and expand.
- tmpfs vs overlayfs: prefer tmpfs for pure ephemeral with a copy-on-write overlay if we need base sharing.
Update (T+2): rootfs.rs module present; no verification or preparation implemented.

Next Increments (Product-Level)
- Verify and prepare:
  - Given image tag, verify sha-256 and prepare tmpfs/overlay root at work_dir/sandboxes/<id>. Acceptance: failure surfaces ReasonCode::ImageVerifyFailed or RootfsPrepareFailed with message.
- Seal rootfs:
  - Ensure no setuid and minimal device nodes; mount options set to nodev,nosuid,noexec where applicable. Acceptance: attempts to elevate fail.

Anchors
- src/rootfs.rs (prepare_rootfs, seal_rootfs)
- daemon/config.rs (work_dir)

---

