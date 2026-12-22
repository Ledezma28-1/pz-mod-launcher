#!/bin/sh
set -e
cd "$(dirname "$0")"
JAVAC="${JAVAC:-javac}"
JAR="${JARTOOL:-jar}"
JAVA="${JAVA:-java}"
rm -rf out && mkdir -p out
if [ "$1" = "test" ]; then
  "$JAVAC" --release 25 -d out/test $(find src -name '*.java' ! -name '*Patch.java') test/*.java
  "$JAVA" -cp out/test pzmm.meter.SelfTimerTest
  "$JAVA" -cp out/test pzmm.meter.KeyCacheTest
  "$JAVA" -cp out/test pzmm.meter.MeterTest
  exit 0
fi
for v in 2 3; do
  if [ "$v" = 2 ]; then pkg=me.zed_0xff.zombie_buddy; else pkg=me.zed_0xff.zombie_buddy.annotations; fi
  gen="out/gen$v"
  mkdir -p "$gen/pzmm/meter" "$gen/stub"
  for f in src/pzmm/meter/*.java; do
    sed "s/import me\.zed_0xff\.zombie_buddy\.Patch;/import $pkg.Patch;/" "$f" > "$gen/pzmm/meter/$(basename "$f")"
  done
  sed "s/^package .*;/package $pkg;/" stubs/Patch.java > "$gen/stub/Patch.java"
  "$JAVAC" --release 25 -d "out/classes$v" "$gen/stub/Patch.java" "$gen"/pzmm/meter/*.java
  "$JAR" --create --file "out/pzmm-meter-zb$v.jar" -C "out/classes$v" pzmm
done
echo "built: out/pzmm-meter-zb2.jar out/pzmm-meter-zb3.jar"
