# Releasing Ausplit

Executables are distributed exclusively through **GitHub Releases** (never committed to git).

## First-Time GitHub Setup

1. Turn on **Two-Factor Authentication (2FA)** on your GitHub account.
2. On GitHub, create a **new empty repository** named `Ausplit` (`https://github.com/panthpatel12/Ausplit`):
   - Do **not** initialize with a README, license, or `.gitignore`.
   - Start as **Private**, verify everything looks right, and switch to **Public** when ready.
3. Link the local repository and push `main` and your first release tag:
   ```powershell
   git remote add origin https://github.com/panthpatel12/Ausplit.git
   git branch -M main
   git push -u origin main
   ```

## Release Steps (per version)

1. **Update version & changelog**:
   - Bump `version` in `Cargo.toml` and `ausplit-ui/Cargo.toml`.
   - Move changes into a versioned heading in `CHANGELOG.md`.
2. **Build the release executable**:
   ```powershell
   cd ausplit-ui
   .\build-release.ps1
   ```
   This runs backend tests, desktop tests, `cargo build --release`, and copies `Ausplit.exe` to `ausplit-ui\dist\Ausplit.exe`.
3. **Package zip & SHA-256 checksum**:
   ```powershell
   $ver = "1.0.0"
   $zip = ".\dist\Ausplit-v$ver-windows-x64.zip"
   Compress-Archive -Path ".\dist\Ausplit.exe" -DestinationPath $zip -Force
   $hash = (Get-FileHash -Path $zip -Algorithm SHA256).Hash
   "$hash  Ausplit-v$ver-windows-x64.zip" | Out-File -Encoding ascii ".\dist\Ausplit-v$ver-windows-x64.zip.sha256"
   ```
4. **Create an annotated git tag & push**:
   ```powershell
   cd ..
   git tag -a "v$ver" -m "Ausplit v$ver"
   git push origin "v$ver"
   ```
5. **Publish the GitHub Release**:
   - **Via GitHub Web UI**: Go to **Releases -> Draft a new release**, pick tag `v1.0.0`, paste the `CHANGELOG.md` notes, and upload `Ausplit-v1.0.0-windows-x64.zip` and `Ausplit-v1.0.0-windows-x64.zip.sha256`.
   - **Or via GitHub CLI (`gh`)**:
     ```powershell
     gh release create "v$ver" ".\ausplit-ui\dist\Ausplit-v$ver-windows-x64.zip" ".\ausplit-ui\dist\Ausplit-v$ver-windows-x64.zip.sha256" --title "Ausplit v$ver" --notes-file ".\CHANGELOG.md"
     ```

## Proof of Authorship & Provenance

- Keep the full git history intact (`--no-squash` / never rewrite history) and always use annotated tags (`git tag -a`).
- Back up `provenance-private\canary-map.txt` outside the repository in a safe private location.
- Generate a dated SHA-256 provenance manifest outside the repo before publishing:
  ```powershell
  .\scripts\make-provenance.ps1 -OutDir "$env:USERPROFILE\Documents\Ausplit-Provenance" -ReleaseZip ".\ausplit-ui\dist\Ausplit-v1.0.0-windows-x64.zip"
  ```
- Save a dated private copy of the first release zip and the provenance file. Optionally timestamp the provenance file with OpenTimestamps or email its SHA-256 hash to yourself.
