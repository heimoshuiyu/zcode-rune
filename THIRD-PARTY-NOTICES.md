# Third-Party Notices

This file summarizes third-party components, adapted code, assets, and license obligations for `zcode-rune`. First-party code in this repository is licensed under the MIT License in the root `LICENSE` file. Section 6 of the Apache License 2.0 does not grant trademark rights; see `NOTICE` and `assets/SOURCES.md`.

Static license texts distributed with release packages are collected under `packaging/licenses/`: `RUNE-LICENSE-MIT.txt`, `RUNE-THIRD-PARTY-NOTICES.md`, `INTER-OFL-1.1.txt`, `IBMPLEXMONO-OFL-1.1.txt`, `KATEX-OFL-1.1.txt`, `KATEX-FONT-NOTICE.txt`, `ZCODE-LICENSE-Apache-2.0.txt`, and `ZCODE-NOTICE.md`. Some large ZCode runtime notices are staged into the runtime pack at package time and are intentionally not committed to this repository (see Section 9).

## 1. Rune (`anomalyco/rune`)

`zcode-rune` depends on Rune as a pinned Cargo git dependency in `Cargo.toml`:

```toml
rune = { git = "https://github.com/anomalyco/rune", rev = "521264d37095fc50112d955e08dfcfebd3f56433", ... }
```

Rune is not vendored into this repository. A verbatim copy of Rune's MIT license is shipped as `packaging/licenses/RUNE-LICENSE-MIT.txt`:

```text
MIT License

Copyright (c) 2026 Anomaly

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

Rune aggregates third-party components (including KaTeX fonts under SIL Open Font License 1.1, the sandboxed RaTeX display-math typesetter and its wasm dependencies, Chromium Windows cursor bitmaps, and Win32 FFI bindings) in Rune's `THIRD_PARTY_NOTICES.md` (https://github.com/anomalyco/rune/blob/dev/THIRD_PARTY_NOTICES.md). A verbatim copy is shipped as `packaging/licenses/RUNE-THIRD-PARTY-NOTICES.md`, together with `packaging/licenses/KATEX-OFL-1.1.txt` and `packaging/licenses/KATEX-FONT-NOTICE.txt`. Redistributors should preserve these notices and font license files alongside binaries.

## 2. OpenCode (`anomalyco/opencode`)

Portions of this repository are adapted from OpenCode Desktop:

- `src/vt/` — adapted from OpenCode's `crates/terminal` terminal VT emulator/FFI/snapshot slice (OpenCode revision `4d0503ab`; `libghostty-vt` v1.4.0, commit `83fb95624b0439ee660c2679b43b38c8b63769cd`).
- `src/ui/html_preview/` — `dom_lite.rs`, `parse.rs`, and `entities.rs` are vendored/adapted from OpenCode's `packages/desktop/features/files/src/html` inert HTML tokenizer/DOM/entity parser.

```text
MIT License

Copyright (c) 2025 opencode

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## 3. Ghostty / `libghostty-vt`

The optional native terminal VT library `libghostty-vt` (`v1.4.0`, commit `83fb95624b`, https://github.com/ghostty-org/ghostty) is linked on Linux x86_64 when available via `build.rs` from a locally cached or user-supplied static library. It is not bundled in this repository and is not required on other targets, where terminal rendering falls back to the ANSI log view. Ghostty is licensed under the MIT License:

```text
MIT License

Copyright (c) 2024 Mitchell Hashimoto, Ghostty contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## 4. Icons — Lucide and Feather

`src/icons.rs` contains Lucide icon path data mirroring `lucide-react` v1.17.0 used by ZCode. Lucide is licensed under the ISC License, and several Lucide icons (including check, chevron-*, info, minus, plus, search, trash-2, and x) are derived from Feather under the MIT License.

```text
ISC License

Copyright (c) 2026 Lucide Icons and Contributors

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

```text
The MIT License (MIT)

Copyright (c) 2013-present Cole Bemis

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## 5. ZCode (`zai-org/ZCode`)

`zcode-rune` derives design tokens, i18n strings, documentation, the `Z.svg` mark, bundled asset copies, and optional runtime-pack files from `zai-org/ZCode` (ZCode v4.2.0, commit `82a618d43999f50b22115cfba5d602ec2c6b9e8b`), which is licensed under the Apache License 2.0 (Copyright 2026 Z.AI Co., Ltd).

- Full upstream Apache-2.0 license text: `packaging/licenses/ZCODE-LICENSE-Apache-2.0.txt` (also `assets/ZCODE-LICENSE-Apache-2.0.txt`).
- Upstream notice copy: `packaging/licenses/ZCODE-NOTICE.md` (also `assets/ZCODE-NOTICE.md`; verbatim copy from `zai-org/ZCode`, applying to the upstream ZCode components and assets, not to this repository's MIT-licensed first-party code).
- Full upstream transitive third-party notices and source inventory: https://github.com/zai-org/ZCode/blob/main/THIRD-PARTY-NOTICES.md and https://github.com/zai-org/ZCode/blob/main/third-party/inventory.json . They include notices for npm packages, copied source/assets, and native tools redistributed in ZCode-built bundles. Release runtime packs include staged copies under `licenses/` (see Section 9).
- `docs/i18n-phase1.json` and `docs/theme-tokens-computed.json` are derived from ZCode (`packages/ui/src/i18n/locales/` and design tokens in `packages/ui/src/styles.css` at the pinned revision); `docs/parity/` and `docs/design-spec.md` summarize/compare ZCode source and design specifications. These derived data/documentation files remain subject to ZCode's Apache-2.0 terms and upstream notices.
- Bundled icons (`assets/provider-icons/`, `assets/plugin-icons/`, `assets/document-skill-icons/`, `assets/cli-icons/`, `assets/channel-icons/`) and `assets/Z.svg` have per-file provenance and brand/trademark notes in `assets/SOURCES.md`.

## 6. Notable Cargo dependency licenses

The Rust dependency graph resolved by `Cargo.lock` uses permissive licenses only; there are no GPL, AGPL, LGPL, MPL, or non-commercial dependencies. Notable obligations include:

### `rune-text-fonts` — `MIT AND OFL-1.1` (Inter and IBM Plex Mono)

Rune's `rune-text-fonts` crate (and Rune's bundled assets) ships `Inter` and `IBM Plex Mono` typefaces under the SIL Open Font License 1.1, alongside MIT-licensed font code:

- **Inter** — Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter). Full license text shipped as `packaging/licenses/INTER-OFL-1.1.txt`:

```text
Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)

This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
http://scripts.sil.org/OFL

-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION AND CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
```

- **IBM Plex Mono** — Copyright © 2017 IBM Corp. with Reserved Font Name "Plex". Licensed under the SIL Open Font License, Version 1.1; full license text shipped as `packaging/licenses/IBMPLEXMONO-OFL-1.1.txt`.
- **KaTeX math fonts** — Copyright (c) 2009-2010 Design Science, Inc.; Copyright (c) 2014-2018 Khan Academy (KaTeX), embedded via `rune-kit` `math` feature; full OFL 1.1 text and notice shipped as `packaging/licenses/KATEX-OFL-1.1.txt` and `packaging/licenses/KATEX-FONT-NOTICE.txt` (also summarized in `RUNE-THIRD-PARTY-NOTICES.md`).

### Other notable licenses

- `Unicode-3.0` — `yoke`, `yoke-derive`, `zerofrom`, `zerofrom-derive`, and combined `unicode-ident` terms.
- `BSD-3-Clause` — `rune-svg` (`MIT AND BSD-3-Clause`), `brotli` (`BSD-3-Clause AND MIT`), and packages dual-licensed with Apache-2.0/MIT.
- `Zlib` — `foldhash`, `zlib-rs`, and dual/tri-licensed compression crates.
- `0BSD` — `adler2` (`0BSD OR MIT OR Apache-2.0`).
- `Apache-2.0 WITH LLVM-exception` — `wasmparser` (`Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT`).
- The remaining dependencies are MIT, Apache-2.0, `MIT OR Apache-2.0`, `Apache-2.0 OR MIT`, or `MIT OR Apache-2.0 OR Zlib` licensed. Preserve the copyright and permission notices of all distributed dependency binaries.

## 7. Bundled Node.js 24 LTS runtime (release packages)

Release packages for v0.1.0 bundle the official stripped **Node.js 24 LTS** runtime (`node` / `node.exe` only; `npm`, `npx`, `corepack`, headers, and shared docs are omitted). It is placed alongside the executable or app bundle resources, outside `runtime-pack.zst`, so startup does not need to extract a second large runtime. Node.js is licensed under the MIT License, and its official `LICENSE` file is shipped in the package as `NODE-LICENSE.txt` (which also contains additional third-party license notices bundled by the official Node.js distribution):

```text
Node.js is licensed for use as follows:

"""
Copyright Node.js contributors. All rights reserved.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"""
```

This bundled Node.js runtime is used by the local NDJSON bridge and child tools; users can override it with `--node <path>` / `ZCODE_RUNE_NODE`. When an externally installed Node.js is selected instead, that installation's license applies.

## 8. Bundled Office preview sidecar (`zcode-office-engine` 0.5.1.14)

v0.1.0 release packages bundle `zcode-office-engine` (`zcode-office-engine.exe` on Windows) for read-only `.docx`, `.xlsx`, and `.pptx` preview. It is built from `anomalyco/opencode`'s standalone `opencode-office-engine` (0.5.1.14, `office-protocol` v1) and discovered locally by `src/ui/office_preview.rs` from `ZCODE_OFFICE_ENGINE_BIN`, the executable directory, macOS `../Resources`, Linux `../lib/zcode-rune` / `../share/zcode-rune`, Windows `%LOCALAPPDATA%`, or `~/.local/bin` (never `PATH`). Its upstream license and notice texts are shipped in `packaging/licenses/` and each package's `licenses/` directory:

- **OpenCode / `opencode-office-engine`** — MIT License (Copyright (c) 2025 opencode; Copyright (c) 2026 Anomaly): `OPENCODE-LICENSE-MIT.txt`, `OPENCODE-DESKTOP-LICENSE-MIT.txt`.
- **BetterOffice (`openooxml/betteroffice`)** — Apache License 2.0 (Copyright 2026 Elia Hilse, The OpenOOXML Project): `BETTEROFFICE-LICENSE-Apache-2.0.txt`, `BETTEROFFICE-NOTICE.txt`.
- **Vello (`vello` 0.11.0 and companion crates)** — dual-licensed MIT OR Apache-2.0: `VELLO-LICENSE-MIT.txt`, `VELLO-LICENSE-Apache-2.0.txt`.

## 9. Redistributed ZCode runtime-pack contents (`ZCRPACK1` / `embedded-runtime`)

`runtime-pack.zst` is built by `scripts/bundle-runtime.mjs` (one pack per target under `target/runtime-pack-<target>.zst` for `linux-x64`, `darwin-arm64`, and `win32-x64`; default `target/runtime-pack.zst`) and can be embedded with the `embedded-runtime` Cargo feature. In addition to this repository's bridge code, the pack redistributes:

- **ZCode (`zai-org/ZCode`) files** — `bridge.cjs` (compiled against ZCode services/shared/desktop extension modules), `zcode.cjs` (ZCode CLI bundle), `config/provider/zcode-builtin.json`, and Chrome extension assets. ZCode is Apache-2.0 (Copyright 2026 Z.AI Co., Ltd). Every pack includes these files under `licenses/`:
  - `licenses/ZCODE-LICENSE-Apache-2.0.txt` — upstream Apache-2.0 license text;
  - `licenses/ZCODE-NOTICE.md` — upstream ZCode notice;
  - `licenses/ZCODE-THIRD-PARTY-NOTICES.md` — verbatim upstream `THIRD-PARTY-NOTICES.md` from the ZCode checkout (about 3.5 MB; staged at package time, not committed to this repository);
  - `licenses/ZCODE-third-party-inventory.json` — verbatim upstream `third-party/inventory.json` (staged at package time, not committed to this repository).
- **`node-pty`** — MIT License; Copyright (c) 2012-2015 Christopher Jeffrey, Copyright (c) 2016 Daniel Imms, and other node-pty contributors. Packaged license file: `licenses/node-pty-LICENSE`.
- **`@napi-rs/keyring`** (and its platform binary package, e.g. `@napi-rs/keyring-<platform>`) — MIT License; Copyright (c) 2020 N-API for Rust. Packaged license file: `licenses/keyring-LICENSE`; the platform binary package also carries its upstream `LICENSE.third-party.md` listing bundled Rust crates inside the pack's `node_modules/@napi-rs/keyring-<platform>/` tree.
- **`playwright-core`** — Apache-2.0 License; Copyright (c) Microsoft Corporation. Includes code derived from the Puppeteer project under the Apache-2.0 license. Packaged license file: `licenses/playwright-core-LICENSE`; upstream NOTICE:

```text
Playwright
Copyright (c) Microsoft Corporation

This software contains code derived from the Puppeteer project (https://github.com/puppeteer/puppeteer),
available under the Apache 2.0 license (https://github.com/puppeteer/puppeteer/blob/master/LICENSE).
```

Redistributing a binary with the embedded runtime pack requires complying with all of the above licenses and notices. Keep the pack's `licenses/` directory intact and also provide `packaging/licenses/` texts with the release.
