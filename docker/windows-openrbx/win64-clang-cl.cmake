set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_SYSTEM_PROCESSOR AMD64)
set(CMAKE_CROSSCOMPILING TRUE)

set(XWIN_ROOT "/xwin")

set(CMAKE_C_COMPILER /usr/local/bin/clang-cl)
set(CMAKE_CXX_COMPILER /usr/local/bin/clang-cl)
set(CMAKE_C_COMPILER_TARGET x86_64-pc-windows-msvc)
set(CMAKE_CXX_COMPILER_TARGET x86_64-pc-windows-msvc)
set(CMAKE_LINKER /usr/local/bin/lld-link)
set(CMAKE_AR /usr/local/bin/llvm-lib)
set(CMAKE_RC_COMPILER /usr/local/bin/llvm-rc)
set(CMAKE_MT /usr/local/bin/llvm-mt)

set(XWIN_INCLUDE_FLAGS
  "-imsvc${XWIN_ROOT}/crt/include"
  "-imsvc${XWIN_ROOT}/sdk/include/ucrt"
  "-imsvc${XWIN_ROOT}/sdk/include/um"
  "-imsvc${XWIN_ROOT}/sdk/include/shared"
  "-imsvc${XWIN_ROOT}/sdk/include/winrt"
  "-imsvc${XWIN_ROOT}/sdk/include/cppwinrt"
)
string(JOIN " " XWIN_INCLUDE_STR ${XWIN_INCLUDE_FLAGS})

set(XWIN_LIB_FLAGS
  "/libpath:${XWIN_ROOT}/crt/lib/x86_64"
  "/libpath:${XWIN_ROOT}/sdk/lib/ucrt/x86_64"
  "/libpath:${XWIN_ROOT}/sdk/lib/um/x86_64"
)
string(JOIN " " XWIN_LIB_STR ${XWIN_LIB_FLAGS})

set(CMAKE_C_FLAGS_INIT "--target=x86_64-pc-windows-msvc ${XWIN_INCLUDE_STR} -Wno-nonportable-include-path -Wno-microsoft-include -Wno-incompatible-function-pointer-types")
set(CMAKE_CXX_FLAGS_INIT "--target=x86_64-pc-windows-msvc ${XWIN_INCLUDE_STR} -Wno-nonportable-include-path -Wno-microsoft-include -Wno-c++11-narrowing")
set(CMAKE_RC_FLAGS_INIT "/I${XWIN_ROOT}/crt/include /I${XWIN_ROOT}/sdk/include/ucrt /I${XWIN_ROOT}/sdk/include/um /I${XWIN_ROOT}/sdk/include/shared")

set(CMAKE_EXE_LINKER_FLAGS_INIT "${XWIN_LIB_STR}")
set(CMAKE_SHARED_LINKER_FLAGS_INIT "${XWIN_LIB_STR}")
set(CMAKE_MODULE_LINKER_FLAGS_INIT "${XWIN_LIB_STR}")

set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreadedDLL")
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)
set(CMAKE_USE_WIN32_THREADS_INIT 1 CACHE INTERNAL "")
set(CMAKE_HAVE_PTHREADS_CREATE "" CACHE INTERNAL "")
set(CMAKE_HAVE_PTHREAD_CREATE "" CACHE INTERNAL "")
set(HAVE_LIBATOMIC "" CACHE INTERNAL "")
set(HAVE_LIBDL "" CACHE INTERNAL "")
set(HAVE_LIBM "" CACHE INTERNAL "")
set(HAVE_LIBRT "" CACHE INTERNAL "")
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY BOTH)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE BOTH)
set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE BOTH)
