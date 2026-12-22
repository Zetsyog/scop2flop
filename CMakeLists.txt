cmake_minimum_required(VERSION 3.22)
project(
  scop2flop
  VERSION 0.2.0
  DESCRIPTION "Count the floating-point operations of SCoPs in C code"
  LANGUAGES C CXX)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

list(APPEND CMAKE_MODULE_PATH "${CMAKE_CURRENT_LIST_DIR}/cmake")

if(NOT CMAKE_BUILD_TYPE AND NOT CMAKE_CONFIGURATION_TYPES)
  set(CMAKE_BUILD_TYPE
      Release
      CACHE STRING "Build type" FORCE)
endif()
message(STATUS "Build type: ${CMAKE_BUILD_TYPE}")

option(SCOP2FLOP_FETCH_DEPS
       "Download and build osl and clan when they are not installed" ON)
set(SCOP2FLOP_WITH_PET
    AUTO
    CACHE STRING "Build the pet frontend: ON, OFF or AUTO")
set_property(CACHE SCOP2FLOP_WITH_PET PROPERTY STRINGS ON OFF AUTO)
set(SCOP2FLOP_PET_SYSTEM_INCLUDES
    ""
    CACHE STRING
          "Colon-separated include directories always passed to pet's clang (default: those of the C compiler)")
option(BUILD_TESTING "Build the regression tests" ON)

find_package(PkgConfig REQUIRED)

# barvinok (also provides isl, and pet when built with it)
pkg_check_modules(BARVINOK REQUIRED IMPORTED_TARGET barvinok)

# osl and clan
include(osl_clan)

# pet
set(SCOP2FLOP_HAVE_PET OFF)
if(NOT SCOP2FLOP_WITH_PET STREQUAL "OFF")
  find_path(
    PET_INCLUDE_DIR pet.h
    HINTS ${BARVINOK_INCLUDE_DIRS}
    PATH_SUFFIXES include)
  find_library(
    PET_LIBRARY pet
    HINTS ${BARVINOK_LIBRARY_DIRS}
    PATH_SUFFIXES lib)
  if(PET_INCLUDE_DIR AND PET_LIBRARY)
    set(SCOP2FLOP_HAVE_PET ON)
    add_library(scop2flop::pet UNKNOWN IMPORTED)
    set_target_properties(
      scop2flop::pet PROPERTIES IMPORTED_LOCATION "${PET_LIBRARY}"
                                INTERFACE_INCLUDE_DIRECTORIES "${PET_INCLUDE_DIR}")
  elseif(SCOP2FLOP_WITH_PET STREQUAL "ON")
    message(FATAL_ERROR "SCOP2FLOP_WITH_PET=ON but pet was not found "
                        "(build barvinok with --with-pet=bundled)")
  endif()
endif()
message(STATUS "pet frontend: ${SCOP2FLOP_HAVE_PET}")

add_library(
  scop2flop_core STATIC
  src/ast.c
  src/cexpr.c
  src/flops.c
  src/frontend.c
  src/frontend_clan.c
  src/frontend_pet.c
  src/lexer.c
  src/ops.c
  src/symtab.c
  src/util.c)
target_include_directories(scop2flop_core PUBLIC src)
target_link_libraries(scop2flop_core PUBLIC scop2flop::clan scop2flop::osl
                                            PkgConfig::BARVINOK)
if(SCOP2FLOP_HAVE_PET)
  target_link_libraries(scop2flop_core PUBLIC scop2flop::pet)
  target_compile_definitions(scop2flop_core PRIVATE SCOP2FLOP_HAVE_PET)
  # pet parses with an in-process clang that may not know where the C library
  # headers are (e.g. with Nix). Default to the C compiler's include
  # directories that hold the C library headers.
  set(pet_includes "${SCOP2FLOP_PET_SYSTEM_INCLUDES}")
  if(NOT pet_includes)
    foreach(dir IN LISTS CMAKE_C_IMPLICIT_INCLUDE_DIRECTORIES)
      if(EXISTS "${dir}/stdio.h" AND NOT dir MATCHES "/gcc/|/clang/")
        list(APPEND pet_includes "${dir}")
      endif()
    endforeach()
    string(REPLACE ";" ":" pet_includes "${pet_includes}")
  endif()
  message(STATUS "pet system include directories: ${pet_includes}")
  target_compile_definitions(
    scop2flop_core PRIVATE SCOP2FLOP_PET_SYSTEM_INCLUDES="${pet_includes}")
endif()

if(CMAKE_C_COMPILER_ID MATCHES "GNU|Clang")
  target_compile_options(scop2flop_core PRIVATE -Wall -Wextra -Wpedantic)
endif()

add_executable(scop2flop src/main.c)
target_link_libraries(scop2flop PRIVATE scop2flop_core)
target_compile_definitions(scop2flop
                           PRIVATE SCOP2FLOP_VERSION="${PROJECT_VERSION}")
if(CMAKE_C_COMPILER_ID MATCHES "GNU|Clang")
  target_compile_options(scop2flop PRIVATE -Wall -Wextra -Wpedantic)
endif()
# barvinok and NTL are C++: link with the C++ driver so that the matching
# C++ runtime is used.
set_target_properties(scop2flop PROPERTIES LINKER_LANGUAGE CXX)

install(TARGETS scop2flop RUNTIME DESTINATION bin)

if(BUILD_TESTING)
  enable_testing()
  add_subdirectory(tests)
endif()
