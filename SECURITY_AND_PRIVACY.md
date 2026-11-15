# notMusic: Spotify Edition — Security, Privacy & Integrity Specification

## 1. Zero-Trust Client Authentication Architecture

### 1.1 Prohibition of Embedded Secrets
Under no circumstances does notMusic compile or embed Spotify Client Secrets into any executable binary, APK, or configuration manifest. Relying on reverse-engineering or client secret extraction creates severe attack vectors and violates Spotify Developer Terms of Service. Instead, the application exclusively implements RFC 7636 (PKCE).

### 1.2 PKCE Implementation Details
- **Code Verifier:** Generated using high-entropy secure pseudo-random bytes conforming to RFC 7636 Section 4.1 ($[A-Z, a-z, 0-9, -, ., _, ~]$) with a length of 64 octets.
- **Code Challenge:** Calculated as `BASE64URL-ENCODE(SHA256(ASCII(code_verifier)))` without padding.
- **CSRF State Parameter:** Unique 16-character random token verified on redirect return to protect against cross-site request forgery attacks.

---

## 2. Token Vault & On-Device Storage

Tokens are never saved in plaintext.
1. **Desktop Platforms (Windows, Linux, macOS):** Stored using `crate::vault`, leveraging OS-level hardware security APIs:
   - Windows: Windows Data Protection API (`DPAPI`).
   - macOS: Apple Keychain Services API.
   - Linux: Secret Service API / Libsecret.
2. **Android:** Stored strictly inside the application's private internal storage directory (`/data/user/0/com.notmusic.app/files`), accessible exclusively by the application UID and protected by Linux kernel filesystem permissions and SELinux policies.

---

## 3. Privacy, Telemetry & DRM Guarantees
- **No Third-Party Analytics:** The application contains zero trackers, no Google Firebase Analytics, no Facebook SDK, and no telemetry pings.
- **Respect for Spotify Digital Rights Management:** notMusic never strips DRM, intercepts encrypted bitstreams, or attempts to download or store raw Spotify audio chunks. Playback is driven strictly through sanctioned Spotify endpoints (App Remote IPC or Connect Web API).
