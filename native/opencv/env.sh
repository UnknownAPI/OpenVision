# Sourced (bash): points the `opencv` crate at the OpenCV built from
# native/opencv/vcpkg.json and at libclang, for `--features opencv` builds.
#
#   OV_OPENCV_ROOT  the vcpkg install root of that manifest, triplet included
#                   (default: $HOME/vcpkg/installed-openvision/<triplet>, with
#                   x64-windows-static-md, x64-linux, arm64-osx or x64-osx)
#   OV_LLVM_BIN     the directory with libclang (Windows default:
#                   C:/Program Files/LLVM/bin; elsewhere the system's is
#                   found by the crate when this is not set)
#
# See docs/opencv.md and docs/native-dependencies.md.
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) ov_platform=windows; ov_triplet=x64-windows-static-md ;;
  Darwin)
    ov_platform=macos
    if [ "$(uname -m)" = arm64 ]; then ov_triplet=arm64-osx; else ov_triplet=x64-osx; fi
    ;;
  *) ov_platform=linux; ov_triplet=x64-linux ;;
esac
root="${OV_OPENCV_ROOT:-$HOME/vcpkg/installed-openvision/$ov_triplet}"
if [ "$ov_platform" = windows ]; then
  # Git Bash: the build script is a Windows program; give it Windows paths.
  llvm="${OV_LLVM_BIN:-C:/Program Files/LLVM/bin}"
  export PATH="$(cygpath -u "$llvm"):$PATH"
  root="$(cygpath -m "$root")"
  export LIBCLANG_PATH="$(cygpath -m "$llvm")"
elif [ -n "${OV_LLVM_BIN:-}" ]; then
  export LIBCLANG_PATH="$OV_LLVM_BIN"
  # The binding generator loads libclang when it runs: let the loader find it.
  if [ "$ov_platform" = macos ]; then
    export DYLD_FALLBACK_LIBRARY_PATH="$OV_LLVM_BIN${DYLD_FALLBACK_LIBRARY_PATH:+:$DYLD_FALLBACK_LIBRARY_PATH}"
  else
    export LD_LIBRARY_PATH="$OV_LLVM_BIN${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  fi
fi
export OPENCV_INCLUDE_PATHS="$root/include/opencv4"
export OPENCV_LINK_PATHS="$root/lib"
# Static libraries in link order. vcpkg names them with the major version
# (opencv_core4) on Windows; the name is read from the installation.
ov_v=""
if [ -e "$root/lib/opencv_core4.lib" ] || [ -e "$root/lib/libopencv_core4.a" ]; then ov_v=4; fi
if [ "$ov_platform" = windows ]; then
  # ole32 for cv::tempfile (CoCreateGuid).
  export OPENCV_LINK_LIBS="static=opencv_photo$ov_v,static=opencv_objdetect$ov_v,static=opencv_calib3d$ov_v,static=opencv_features2d$ov_v,static=opencv_flann$ov_v,static=opencv_video$ov_v,static=opencv_imgproc$ov_v,static=opencv_core$ov_v,static=quirc,static=libzs,ole32"
  export OPENCV_MSVC_CRT=dynamic
else
  # The C++ standard library is linked by the crate's own C++ wrapper.
  export OPENCV_LINK_LIBS="static=opencv_photo$ov_v,static=opencv_objdetect$ov_v,static=opencv_calib3d$ov_v,static=opencv_features2d$ov_v,static=opencv_flann$ov_v,static=opencv_video$ov_v,static=opencv_imgproc$ov_v,static=opencv_core$ov_v,static=quirc,static=z"
fi
unset ov_v
