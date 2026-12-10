# Sourced (bash): points the `opencv` crate at the OpenCV built from
# native/opencv/vcpkg.json and at libclang, for `--features opencv` builds.
#
#   OV_OPENCV_ROOT  the vcpkg install root of that manifest, triplet included
#                   (default: $HOME/vcpkg/installed-openvision/x64-windows-static-md)
#   OV_LLVM_BIN     the directory with libclang (default: C:/Program Files/LLVM/bin)
#
# See docs/opencv.md.
root="${OV_OPENCV_ROOT:-$HOME/vcpkg/installed-openvision/x64-windows-static-md}"
llvm="${OV_LLVM_BIN:-C:/Program Files/LLVM/bin}"
export LIBCLANG_PATH="$llvm"
case "$(uname -s)" in
  # Git Bash: the build script is a Windows program; give it Windows paths.
  MINGW*|MSYS*|CYGWIN*)
    export PATH="$(cygpath -u "$llvm"):$PATH"
    root="$(cygpath -m "$root")"
    llvm="$(cygpath -m "$llvm")"
    export LIBCLANG_PATH="$llvm"
    ;;
esac
export OPENCV_INCLUDE_PATHS="$root/include/opencv4"
export OPENCV_LINK_PATHS="$root/lib"
# Static libraries in link order; ole32 for cv::tempfile (CoCreateGuid) on Windows.
export OPENCV_LINK_LIBS="static=opencv_imgproc4,static=opencv_core4,static=libzs,ole32"
export OPENCV_MSVC_CRT=dynamic
