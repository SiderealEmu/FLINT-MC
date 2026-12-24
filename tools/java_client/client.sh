#!/bin/bash
# A Java client of any version (get.py) without a screen: client.sh VERSION NAME PORT [DISPLAY]
# SERVICES=<port of tools/fake_services.py> signs it in there, for servers in online mode.
V=$1; N=$2; P=$3; D=${4:-77}; C=${CLIENTS:-/tmp/java_clients}; G=$C/$V/game; mkdir -p $G $C/$V/nat; cd $G
cat > options.txt <<O
renderDistance:4
simulationDistance:5
narrator:0
tutorialStep:none
onboardAccessibility:false
skipMultiplayerWarning:true
pauseOnLostFocus:false
guiScale:2
maxFps:20
soundCategory_master:0.0
O
U=$(python3 -c "
import hashlib,uuid,sys;h=bytearray(hashlib.md5(('OfflinePlayer:'+sys.argv[1]).encode()).digest());h[6]=h[6]&15|48;h[8]=h[8]&63|128;print(uuid.UUID(bytes=bytes(h)))" $N)
export DISPLAY=:$D LIBGL_ALWAYS_SOFTWARE=1 SDL_VIDEO_FORCE_EGL=1 SDL_VIDEO_DRIVER=x11 LP_NUM_THREADS=2
T=0; W=
[ -n "$SERVICES" ] && { T="$N,$U"; W="-Dminecraft.api.discovery.host=http://127.0.0.1:$SERVICES/discovery"; for h in session services profiles auth account; do W="$W -Dminecraft.api.$h.host=http://127.0.0.1:$SERVICES"; done; }
unset JAVA_TOOL_OPTIONS _JAVA_OPTIONS
exec nice ${JAVA:-/usr/lib/jvm/java-25-openjdk-amd64/bin/java} $W -Xmx1500m -XX:StackShadowPages=32 --enable-native-access=ALL-UNNAMED --add-exports java.base/jdk.internal.misc=ALL-UNNAMED -Djava.library.path=$C/$V/nat -Dorg.lwjgl.system.SharedLibraryExtractPath=$C/$V/nat -Dio.netty.native.workdir=$C/$V/nat -cp $(cat $C/$V/cp) net.minecraft.client.main.Main --username $N --version $V --gameDir $G --assetsDir $C/assets --assetIndex $(cat $C/$V/index) --uuid $U --accessToken $T --userType msa --versionType release --width 854 --height 480 --quickPlayMultiplayer 127.0.0.1:$P
