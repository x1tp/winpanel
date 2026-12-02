# WinPanel

Native Rust Control Panel and instant Search launcher for Windows 11.

**Website & Downloads:** [https://windows-apps.co.uk](https://windows-apps.co.uk)

## Included Components

- **`crates/rcp-app` (`rcp-app.exe`)** — Native Fluent Control Panel covering 17 Windows 11 domains (Overview & integrated Clearspace Disk Cleanup, Display with 15-second safe revert, Sound & per-app WASAPI mixer, Network/DNS/VPN, Devices & Game Controller drift tester, Power & Battery health, Apps & Startup, Services, Firewall/Tasks/Hosts, Streamline privacy & process inspector, and atomic undo + `.reg` export).
- **`crates/rcp-launcher` (`rcp-launcher.exe`)** — **WinPanel Search**, an instant `Win`-key native Win32/DWM Fluent command palette with app-first ranking, MRU query learning, local file indexing, calculator, Windows 11 Dark/Light theme sync, and one-click *Restore Microsoft Search*.
- **`crates/rcp-helper` (`rcp-helper.exe`)** — Allowlisted, SDDL-locked named-pipe elevation helper invoked via UAC only when an administrator setting requires elevation.
- **`crates/win-api` & `crates/core-model`** — Typed Windows API wrappers (Win32, COM, WinRT, Registry, WASAPI, WMI/CIM) and shared data models.
- **`site/`** — Source for [windows-apps.co.uk](https://windows-apps.co.uk), deployed on Cloudflare Workers Static Assets via the `cf` CLI.

## Building from Source

Requirements: Windows 11 (x64), Rust MSVC toolchain, Visual Studio C++ Build Tools (including Windows SDK `rc.exe`).

```powershell
# Run workspace tests
cargo test --workspace

# Build release executables (rcp-app.exe, rcp-launcher.exe, rcp-helper.exe)
cargo build --release --workspace
```

## Code signing policy

See the [code signing policy](CODE_SIGNING_POLICY.md) for signing status, signing scope and privacy.

## Microsoft Store / MSIX packaging

On Windows with the Windows SDK installed, run `pwsh -File packaging/build-msix.ps1` to build an unsigned x64 MSIX in `dist/msix/`. Use `-SkipBuild` with existing release executables. See the [packaging script](packaging/build-msix.ps1) for the version, publisher and output options.

For Store submission, match the package name, publisher and publisher display name to the Partner Center identity. Set the repository variable `MSIX_PUBLISHER` for Actions builds or pass `-Publisher` locally. Keep the fourth version component at zero and follow the Store’s version requirements. Store certification and signing take place in Partner Center.

## Security

See the [security policy](SECURITY.md) for private vulnerability reporting and SHA-256 verification.

## License

MIT License — © 2026 Mike Ellis ([windows-apps.co.uk](https://windows-apps.co.uk)). See [LICENSE](LICENSE).
