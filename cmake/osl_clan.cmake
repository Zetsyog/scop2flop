# Provide the imported targets scop2flop::osl and scop2flop::clan, either from
# an installation (CMAKE_PREFIX_PATH, system paths) or, when
# SCOP2FLOP_FETCH_DEPS is ON, by downloading and building them.

find_path(OSL_INCLUDE_DIR osl/osl.h)
find_library(OSL_LIBRARY osl)
find_path(CLAN_INCLUDE_DIR clan/clan.h)
find_library(CLAN_LIBRARY clan)
find_library(GMP_LIBRARY gmp REQUIRED)

if(OSL_INCLUDE_DIR
   AND OSL_LIBRARY
   AND CLAN_INCLUDE_DIR
   AND CLAN_LIBRARY)
  message(STATUS "Using installed osl: ${OSL_LIBRARY}")
  message(STATUS "Using installed clan: ${CLAN_LIBRARY}")
  add_library(scop2flop::osl UNKNOWN IMPORTED)
  set_target_properties(
    scop2flop::osl
    PROPERTIES IMPORTED_LOCATION "${OSL_LIBRARY}"
               INTERFACE_INCLUDE_DIRECTORIES "${OSL_INCLUDE_DIR}"
               INTERFACE_LINK_LIBRARIES "${GMP_LIBRARY}")
  add_library(scop2flop::clan UNKNOWN IMPORTED)
  set_target_properties(
    scop2flop::clan
    PROPERTIES IMPORTED_LOCATION "${CLAN_LIBRARY}"
               INTERFACE_INCLUDE_DIRECTORIES "${CLAN_INCLUDE_DIR}"
               INTERFACE_LINK_LIBRARIES scop2flop::osl)
  return()
endif()

if(NOT SCOP2FLOP_FETCH_DEPS)
  message(FATAL_ERROR "osl and clan were not found and SCOP2FLOP_FETCH_DEPS "
                      "is OFF; install them or set CMAKE_PREFIX_PATH")
endif()

message(STATUS "osl/clan not found: they will be downloaded and built")
include(ExternalProject)

set(DEPS_PREFIX ${CMAKE_CURRENT_BINARY_DIR}/deps)
set(DEPS_INCLUDE ${DEPS_PREFIX}/include)
file(MAKE_DIRECTORY ${DEPS_INCLUDE})

ExternalProject_Add(
  osl-src
  GIT_REPOSITORY https://github.com/periscop/openscop.git
  GIT_TAG 0.9.7
  GIT_SHALLOW true
  PREFIX ${CMAKE_CURRENT_BINARY_DIR}/osl
  BUILD_IN_SOURCE true
  CONFIGURE_COMMAND ./autogen.sh && ./configure --prefix=${DEPS_PREFIX}
  BUILD_COMMAND make
  INSTALL_COMMAND make install
  UPDATE_DISCONNECTED true
  BUILD_BYPRODUCTS ${DEPS_PREFIX}/lib/libosl.a)

ExternalProject_Add(
  clan-src
  GIT_REPOSITORY https://github.com/periscop/clan.git
  GIT_TAG 0.8.1
  GIT_SHALLOW true
  GIT_SUBMODULES ""
  PREFIX ${CMAKE_CURRENT_BINARY_DIR}/clan
  BUILD_IN_SOURCE true
  CONFIGURE_COMMAND
    ./autogen.sh && ./configure --prefix=${DEPS_PREFIX}
    --with-osl=system --with-osl-prefix=${DEPS_PREFIX}
  BUILD_COMMAND make
  INSTALL_COMMAND make install
  UPDATE_DISCONNECTED true
  DEPENDS osl-src
  BUILD_BYPRODUCTS ${DEPS_PREFIX}/lib/libclan.a)

add_library(scop2flop::osl STATIC IMPORTED GLOBAL)
add_dependencies(scop2flop::osl osl-src)
set_target_properties(
  scop2flop::osl
  PROPERTIES IMPORTED_LOCATION ${DEPS_PREFIX}/lib/libosl.a
             INTERFACE_INCLUDE_DIRECTORIES ${DEPS_INCLUDE}
             INTERFACE_LINK_LIBRARIES "${GMP_LIBRARY}")

add_library(scop2flop::clan STATIC IMPORTED GLOBAL)
add_dependencies(scop2flop::clan clan-src)
set_target_properties(
  scop2flop::clan
  PROPERTIES IMPORTED_LOCATION ${DEPS_PREFIX}/lib/libclan.a
             INTERFACE_INCLUDE_DIRECTORIES ${DEPS_INCLUDE}
             INTERFACE_LINK_LIBRARIES scop2flop::osl)
