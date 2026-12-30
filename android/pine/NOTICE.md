# Pine (vendored)

The `core` module of [Pine](https://github.com/canyie/pine), at commit
`3f45292b7dc00ae547280b586fd03fff3e894313`, with its `xz-embedded` submodule
(https://github.com/tukaani-project/xz-embedded at `d4a9bc83c72d8087fe36ff388e89599626da7873`,
only the decoder sources Pine builds; see `src/main/cpp/external/xz-embedded/COPYING`).

Why it is built here: Maven's `top.canyie.pine:core:0.3.0` ships `libpine.so` with 4 KB-aligned
segments, which Android 15+ reports as not 16 KB page size compatible. This build links it with
16 KB alignment (`CMakeLists.txt`, `-Wl,-z,max-page-size=16384`).

Local changes: the manifest has no `package` (the namespace is in `build.gradle.kts`), and the
linker flags above. Nothing else.

Pine Copyright (c) canyie. AndroidELF Copyright (c) Swift Gan. Licensed under the Anti 996
License, Version 1.0: https://github.com/996icu/996.ICU/blob/master/LICENSE
