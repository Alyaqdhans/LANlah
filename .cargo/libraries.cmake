# Settings for the libraries in C that LANlah contains. Cargo hands this file to CMake.

# LANlah encodes live pictures with 8 bits, so libaom can leave out everything else.
# This is how it recognises what somebody has chosen on the command line.
set(chosen "No help, variable specified on the command line.")
set(CONFIG_REALTIME_ONLY 1 CACHE STRING "${chosen}")
set(CONFIG_AV1_HIGHBITDEPTH 0 CACHE STRING "${chosen}")
set(CONFIG_DENOISE 0 CACHE STRING "${chosen}")
set(CONFIG_QUANT_MATRIX 0 CACHE STRING "${chosen}")
set(CONFIG_LIBYUV 0 CACHE STRING "${chosen}")
set(CONFIG_WEBM_IO 0 CACHE STRING "${chosen}")

# CMake compiles small programs to learn what the compiler can do. Those stay alone.
get_property(is_trial GLOBAL PROPERTY IN_TRY_COMPILE)
if(NOT is_trial)
  set(source "$<COMPILE_LANGUAGE:C,CXX>")
  # Debug builds in Rust ask for debug builds of libraries, which would be far too slow.
  add_compile_definitions("$<$<CONFIG:Debug>:NDEBUG>")
  if(CMAKE_HOST_WIN32)
    # The way from Cargo to Visual Studio loses the optimisation of release builds.
    add_compile_options("$<${source}:/O2>" "$<${source}:/Ob2>")
  else()
    add_compile_options("$<$<AND:${source},$<CONFIG:Debug>>:-O2>")
  endif()
  # Visual Studio compiles one file after the other unless it is told not to.
  if(CMAKE_GENERATOR MATCHES "Visual Studio")
    add_compile_options("$<${source}:/MP>")
  endif()
endif()
