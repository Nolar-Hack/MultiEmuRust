set -e
C=/data/03-Android/ayaneo-lineage/Customization; H=$C/apps/PocketDS-Extra
cd /data/03-Android/ayaneo-lineage/src
export JAVA_HOME=$PWD/prebuilts/jdk/jdk21/linux-x86 PATH=$PWD/prebuilts/jdk/jdk21/linux-x86/bin:$PWD/out/host/linux-x86/bin:$PATH
W=/tmp/pocketds-extra-essai; rm -rf /tmp/pocketds-extra-essai; mkdir -p $W/cls $W/gen
P=$C/device/ayaneo/pocket_ds/parts; I=out/soong/.intermediates; A=$I/device/ayaneo/pocket_ds/parts/PocketDSParts/android_common
PERF=$I/vendor/qcom/opensource/interfaces/perf/2.0/vendor.qti.hardware.perf-V2.0-java/android_common/javac/vendor.qti.hardware.perf-V2.0-java.jar
CP="$(grep -v '^$' $H/tools/classpath.txt | tr '\n' ':' | sed 's#[^:]*PocketDSParts/android_common/busybox/R.jar:*##')$PERF"
FW=$I/frameworks/base/core/res/framework-res/android_common/framework-res.apk
sed 's#android:defaultToDeviceProtectedStorage="true">#android:defaultToDeviceProtectedStorage="true" android:usesNonSdkApi="true" android:extractNativeLibs="true">#' $P/AndroidManifest.xml > $W/AndroidManifest.xml
grep -c usesNonSdkApi $W/AndroidManifest.xml
aapt2 compile --dir $P/res -o $W/res.zip
aapt2 link -o $W/base.apk --manifest $W/AndroidManifest.xml -A $P/assets -I $FW --java $W/gen --proguard $W/aapt.pro --min-sdk-version 37 --target-sdk-version 37 --version-code 37 --version-name 17 $W/res.zip
javac -nowarn -source 17 -target 17 -d $W/cls -cp "$CP" $(find $P/src $W/gen -name '*.java') $H/tools/stub/android/provider/MediaStore.java 2>&1 | grep -v "^Note\|warning" | head -40 || true
rm -rf $W/cls/android; (cd $W/cls && jar tf /data/03-Android/ayaneo-lineage/src/$A/combined/PocketDSParts.jar | grep class$ | grep -v pocketds/parts | head -20 && jar xf /data/03-Android/ayaneo-lineage/src/$A/combined/PocketDSParts.jar vendor android && rm -rf META-INF && jar cf $W/in.jar .)
sed -E "s#^-injars .*#-injars $W/in.jar#; /^-print(mapping|configuration|usage|seeds)/d" $A/proguard_configuration > $W/conf.pro
tr " " "\n" < $A/dex/PocketDSParts.jar.d | grep jar | head -20; find $I/libcore -name "core-oj.jar" -path "*javac*" | head -3; grep -vE '^#|^$' $A/proguard_configuration | grep -E "zzz|^zzz" | head -1 || true
LIBS=(); for j in $(echo "$CP" | tr ":" "\n" | grep -v "^$\|$PERF"); do LIBS+=(--lib "$j"); done; for j in $(sed "s/ /\n/g" $A/dex/PocketDSParts.jar.d | grep -E "core-(oj|libart|all|current)[^/]*jar$"); do LIBS+=(--lib "$j"); done
LIBS+=(--lib $I/libcore/core-oj/android_common_apex31/javac/core-oj.jar)
r8 "${LIBS[@]}" --release --min-api 37 --output $W --pg-conf $W/conf.pro --pg-conf $W/aapt.pro 2>&1 | grep -iE "^error|missing class" | head -12 || true
ls $W/*.dex
cd $W; python3 -I -c "
import zipfile
a=zipfile.ZipFile('base.apk','a',zipfile.ZIP_DEFLATED); a.write('classes.dex','classes.dex',zipfile.ZIP_STORED); a.close()"
cd - >/dev/null
zipalign -f -p 4 $W/base.apk $W/aligned.apk; K=build/make/target/product/security
apksigner sign --key $K/platform.pk8 --cert $K/platform.x509.pem --out $W/PocketDSParts.apk $W/aligned.apk; ls -la $W/PocketDSParts.apk $W/classes.dex
