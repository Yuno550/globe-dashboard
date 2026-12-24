# Passed to CMake for the C++ speech and Ask libraries (see .cargo/config.toml).
# Without this, whisper.cpp is built for the exact processor of the computer that builds it,
# and the program stops with an illegal instruction on one that lacks, say, AVX-512.
set(GGML_NATIVE OFF CACHE BOOL "Build for this computer's own processor only" FORCE)
