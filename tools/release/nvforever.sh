#!/bin/sh
# Runs NVForever with the schemas shipped beside it (nvforever also finds them itself when
# started directly). With no arguments it opens on the main menu. Game data: pass --data
# with your Fallout New Vegas folder (read-only) or set Path= under [Game] in the home's
# NVForever.ini.
# Examples: ./nvforever.sh --data ~/FalloutNV           (the main menu)
#           ./nvforever.sh --play --cell Primm         (playing, straight in Primm)
#           ./nvforever.sh --explore                   (the free-camera explorer)
here=$(cd "$(dirname "$0")" && pwd)
: "${NVF_PLAY_SCRIPT_FUNCTIONS:=$here/schemas/script/functions.json}"
export NVF_PLAY_SCRIPT_FUNCTIONS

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

exec "$here/nvforever" --esm-schema "$here/schemas/fnv" --nif-schema "$here/schemas/nif" "$@"
