#!/bin/bash
# Runs inside the kotor-ci-linux container (see Dockerfile). Mounts: /repo (bare repo, ro), /work (rw),
# /ccache (rw), /game (retail install, ro), /saves (retail saves, ro), /artifacts (research oracles, ro).
# usage: ci.sh <branch> <preset> <jobs> build|test|all|exec [ctest -R regex | shell command for exec]
set -u
BRANCH=$1; PRESET=$2; JOBS=$3; MODE=$4; REGEX=${5:-.}
export CCACHE_DIR=/ccache CCACHE_MAXSIZE=20G CCACHE_SLOPPINESS=pch_defines,time_macros,include_file_mtime,include_file_ctime
export CCACHE_BASEDIR=/work/tree
export KOTOR_INSTALL=/game KOTOR_RETAIL_SAVES=/saves
git config --global safe.directory '*'
mkdir -p /work/tree
cd /work/tree
if [ ! -d .git ]; then git init -q .; fi
git fetch -q /repo/kotor.git "+refs/heads/$BRANCH:refs/remotes/ci/$BRANCH" || { echo "fetch failed"; exit 90; }
git checkout -q -f --detach "refs/remotes/ci/$BRANCH" || exit 91
echo "tree: $(git rev-parse --short HEAD) $BRANCH"
# artifacts: a writable folder (some tools write artifacts/tmp) holding a read-only link to the copied oracles
mkdir -p /work/artifacts_rw && ln -sfn /artifacts/lanes /work/artifacts_rw/lanes && ln -sfn /work/artifacts_rw /work/tree/artifacts
ln -sfn /saves /work/tree/saves
cd /work/tree/engine
BUILD=build/$PRESET
if [ "$MODE" = build ] || [ "$MODE" = all ]; then
    t0=$(date +%s)
    cmake --preset "$PRESET" -DCMAKE_C_COMPILER_LAUNCHER=ccache -DCMAKE_CXX_COMPILER_LAUNCHER=ccache > /work/configure.log 2>&1 || { tail -30 /work/configure.log; exit 92; }
    cmake --build --preset "$PRESET" -- -k 0 -j "$JOBS" > /work/build.log 2>&1
    rc=$?
    echo "build rc=$rc seconds=$(( $(date +%s) - t0 ))"
    ccache -s | grep -E "Hits|Misses" | head -3
    if [ $rc -ne 0 ]; then grep -E "error|Error|FAILED" /work/build.log | head -60; exit 93; fi
fi
if [ "$MODE" = test ] || [ "$MODE" = all ]; then
    t0=$(date +%s)
    # Software GL (llvmpipe) and Vulkan (lavapipe) on a virtual X display, so the window tests run without a GPU.
    export XDG_RUNTIME_DIR=/tmp/xdg LIBGL_ALWAYS_SOFTWARE=1
    mkdir -p "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
    # Wall-clock gates (a worst-of-2000 query time) fail on a throttled shared container, so they run alone afterwards.
    SERIAL='^(kotor_family_pathfinding)$'
    xvfb-run -a -s "-screen 0 1280x800x24" \
    ctest --test-dir "$BUILD" -j "$JOBS" -R "$REGEX" -E "$SERIAL" --output-on-failure --timeout 1800 -O /work/ctest.log \
        > /work/ctest.summary 2>&1
    rc=$?
    if ctest --test-dir "$BUILD" -N -R "$REGEX" | grep -Eq "kotor_family_pathfinding"; then
        xvfb-run -a -s "-screen 0 1280x800x24" \
        ctest --test-dir "$BUILD" -j 1 -R "$SERIAL" --output-on-failure --timeout 1800 -O /work/ctest_serial.log \
            >> /work/ctest.summary 2>&1 || rc=$?
    fi
    grep -E "Test +#|tests passed|tests failed|Total Test time" /work/ctest.summary | tail -400
    echo "ctest rc=$rc seconds=$(( $(date +%s) - t0 ))"
    if [ $rc -ne 0 ]; then grep -n -B2 -A40 "Failed\|\*\*\*" /work/ctest.summary | head -300; fi
    exit $rc
fi
if [ "$MODE" = exec ]; then
    # run an arbitrary command from the engine directory (traces, timings); REGEX carries the command line
    cd /work/tree/engine && echo "$REGEX" | base64 -d | bash
    exit $?
fi
