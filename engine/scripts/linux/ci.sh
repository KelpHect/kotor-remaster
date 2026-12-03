#!/bin/bash
# Runs inside the kotor-ci-linux container (see Dockerfile). Mounts: /repo (bare repo, ro), /work (rw),
# /ccache (rw), /game (retail install, ro), /saves (retail saves, ro), /artifacts (research oracles, ro).
# usage: ci.sh <branch> <preset> <jobs> build|test|all|exec|walk [ctest -R regex | base64 shell command (exec) | base64 key=value lines (walk)]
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
if { [ "$MODE" = build ] || [ "$MODE" = all ] || [ "$MODE" = walk ]; } && [ "${SKIPBUILD:-0}" != 1 ]; then
    t0=$(date +%s)
    # No precompiled headers here: ccache would hand back a cached .gch whose recorded header mtimes belong to another checkout,
    # and GCC then ignores "#pragma once" ("redefinition of struct ..." in every unit). Without PCH ccache is exact.
    cmake --preset "$PRESET" -DCMAKE_DISABLE_PRECOMPILE_HEADERS=ON -DCMAKE_C_COMPILER_LAUNCHER=ccache -DCMAKE_CXX_COMPILER_LAUNCHER=ccache > /work/configure.log 2>&1 || { tail -30 /work/configure.log; exit 92; }
    cmake --build --preset "$PRESET" -- -k 0 -j "$JOBS" > /work/build.log 2>&1
    rc=$?
    echo "build rc=$rc seconds=$(( $(date +%s) - t0 ))"
    ccache -s | grep -E "Hits|Misses" | head -3
    if [ $rc -ne 0 ]; then grep -E "error|Error|FAILED" /work/build.log | head -60; exit 93; fi
    # how many tests the regex selects, so the runner can reserve that many CPUs for the run phase
    ctest --test-dir "$BUILD" -N -R "$REGEX" 2>/dev/null | sed -n "s/^Total Tests: *//p" > /work/ntests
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
if [ "$MODE" = walk ]; then
    # One walk script, no ctest entry. REGEX is base64 of lines: NAME= WALKREL= (path inside the tree, or a name under
    # tests/walk) WALKB64= (the script itself, for a file that is not committed) SAVE= (folder under /saves, empty = --new-game).
    spec=$(echo "$REGEX" | base64 -d)
    get() { sed -n "s/^$1=//p" <<<"$spec" | head -1; }
    NAME=$(get NAME); WALKREL=$(get WALKREL); WALKB64=$(get WALKB64); SAVE=$(get SAVE)
    O=/work/walks/$NAME; rm -rf "$O"; mkdir -p "$O"
    if [ -n "$WALKB64" ]; then
        WALKFILE=$O/input.walk; echo "$WALKB64" | base64 -d > "$WALKFILE"
    else
        WALKFILE=/work/tree/engine/$WALKREL
        [ -f "$WALKFILE" ] || WALKFILE=/work/tree/engine/tests/walk/${WALKREL%.walk}.walk
    fi
    [ -f "$WALKFILE" ] || { echo "walk script not found: $WALKREL"; exit 94; }
    if [ -n "$SAVE" ]; then START=(--module end_m01aa --state-trace-load "/saves/$SAVE"); else START=(--new-game); fi
    t0=$(date +%s)
    timeout 3000 "$BUILD/kotor_engine" "${START[@]}" --input-script "$WALKFILE" --null --headless --fixed-dt 0.0166667 \
        --no-audio --no-movies --saves-dir "$O/saves" --settings-file "$O/settings.ini" --state-trace "$O/trace.tsv" \
        > "$O/log.txt" 2>&1
    rc=$?
    echo "walk $NAME exit=$rc seconds=$(( $(date +%s) - t0 )) log=$O/log.txt"
    grep -a "WALK step\|WALK RESULT" "$O/log.txt" | tail -15
    exit $rc
fi
if [ "$MODE" = count ]; then
    ctest --test-dir "$BUILD" -N -R "$REGEX" 2>/dev/null | sed -n "s/^Total Tests: *//p" > /work/ntests
    exit 0
fi
