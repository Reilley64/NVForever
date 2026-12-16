#!/bin/sh
# Runs NVForever with the schemas shipped beside it (nvforever also finds them itself when
# started directly). With no arguments it opens on the main menu. Game data: pass --data
# with your Fallout New Vegas folder (read-only) or set Path= under [Game] in the home's
# NVForever.ini.
# Examples: ./nvforever.sh --data ~/FalloutNV           (the main menu)
#           ./nvforever.sh --play --cell Primm         (playing, straight in Primm)
#           ./nvforever.sh --explore                   (the free-camera explorer)
here=$(cd "$(dirname "$0")" && pwd)
# NVF_MESA_ANTI_LAG=1 ./nvforever.sh requests Mesa's implicit Vulkan layer for this
# game only, before Vulkan starts. Leave explicit Mesa choices (even empty) alone.
# The loader handles discovery and layer filters. Settings > Graphics > Latency
# reduction still decides whether to pace frames; this does not change the setting.
if [ "${NVF_MESA_ANTI_LAG-}" = 1 ] &&
   [ -z "${ENABLE_LAYER_MESA_ANTI_LAG+x}" ] &&
   [ -z "${DISABLE_LAYER_MESA_ANTI_LAG+x}" ] &&
   [ "$(uname -s)" = Linux ]; then
    export ENABLE_LAYER_MESA_ANTI_LAG=1
fi

# Optional local profiling build. Pin it to the release it was built beside:
# replacing the release automatically falls back to the ordinary executable.
if [ "${NVF_SESSION_PROFILE-}" = 1 ] &&
   [ "$here/nvforever" -ef "$here/profiling/release" ] &&
   [ -x "$here/profiling/nvforever" ] &&
   [ -x "$here/profiling/tracy-capture" ] &&
   [ -r "$here/profiling/session_profile.py" ] &&
   [ -r "$here/profiling/revision" ] &&
   [ -x /usr/bin/python3 ]; then
    # Skip the per-query and condition spans, not system or GPU timings.
    export RUST_LOG="${RUST_LOG:+$RUST_LOG,}bevy_ecs::schedule::executor=warn,bevy_ecs::query=warn,bevy_transform::systems=warn"
    exec "$here/profiling/nvforever" --esm-schema "$here/schemas/fnv" --nif-schema "$here/schemas/nif" "$@"
fi
exec "$here/nvforever" --esm-schema "$here/schemas/fnv" --nif-schema "$here/schemas/nif" "$@"
