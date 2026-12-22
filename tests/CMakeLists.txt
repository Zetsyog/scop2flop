# Unit tests of the expression counter.
add_executable(test_cexpr test_cexpr.c)
target_link_libraries(test_cexpr PRIVATE scop2flop_core)
set_target_properties(test_cexpr PROPERTIES LINKER_LANGUAGE CXX)
add_test(NAME cexpr COMMAND test_cexpr)

# End-to-end cases, run once per available frontend.
set(S2F_FRONTENDS clan)
if(SCOP2FLOP_HAVE_PET)
  list(APPEND S2F_FRONTENDS pet)
endif()

set(KERNELS ${CMAKE_CURRENT_SOURCE_DIR}/kernels)
set(EXPECTED ${CMAKE_CURRENT_SOURCE_DIR}/expected)

# s2f_case(NAME FILE file [ARGS arg...] [EXPECT text | EXPECT_FILE file]
#          [EXIT status] [STDERR_MATCH regex] [FRONTENDS fe...])
# In EXPECT_FILE, @FE@ is replaced by the frontend name.
function(s2f_case name)
  cmake_parse_arguments(T "" "FILE;EXPECT;EXPECT_FILE;EXIT;STDERR_MATCH"
                        "ARGS;FRONTENDS" ${ARGN})
  if(NOT T_FRONTENDS)
    set(T_FRONTENDS clan pet)
  endif()
  if(NOT DEFINED T_EXIT)
    set(T_EXIT 0)
  endif()
  string(REPLACE ";" "|" args "${T_ARGS}")
  foreach(fe IN LISTS T_FRONTENDS)
    if(NOT fe IN_LIST S2F_FRONTENDS)
      continue()
    endif()
    set(defs -DEXE=$<TARGET_FILE:scop2flop> -DFRONTEND=${fe}
             -DFILE=${KERNELS}/${T_FILE} -DARGS=${args} -DEXIT=${T_EXIT})
    if(DEFINED T_EXPECT)
      list(APPEND defs -DEXPECT=${T_EXPECT})
    endif()
    if(DEFINED T_EXPECT_FILE)
      string(REPLACE "@FE@" "${fe}" file "${T_EXPECT_FILE}")
      list(APPEND defs -DEXPECT_FILE=${EXPECTED}/${file})
    endif()
    if(DEFINED T_STDERR_MATCH)
      list(APPEND defs -DSTDERR_MATCH=${T_STDERR_MATCH})
    endif()
    add_test(NAME ${fe}/${name}
             COMMAND ${CMAKE_COMMAND} ${defs} -P
                     ${CMAKE_CURRENT_SOURCE_DIR}/run_case.cmake)
  endforeach()
endfunction()

# gemm: N^2 + 3 N^3
s2f_case(gemm FILE gemm.c ARGS N=10 EXPECT 3100)
s2f_case(gemm-zero FILE gemm.c ARGS N=0 EXPECT 0)
s2f_case(gemm-negative FILE gemm.c ARGS N=-5 EXPECT 0)
s2f_case(gemm-big FILE gemm.c ARGS N=10000000 EXPECT 3000000100000000000000)
s2f_case(gemm-fma FILE gemm.c ARGS --fma N=10 EXPECT 3100)
s2f_case(gemm-fma-1 FILE gemm.c ARGS --fma -w fma=1 N=10 EXPECT 2100)
s2f_case(gemm-mul-0 FILE gemm.c ARGS -w mul=0 N=10 EXPECT 1000)
s2f_case(gemm-symbolic FILE gemm.c EXPECT_FILE gemm.@FE@.txt)
s2f_case(gemm-verbose FILE gemm.c ARGS -v N=10 EXPECT 3100
         STDERR_MATCH "ops: +add=1 mul=2")

# jacobi-1d: 3 T (N - 2)
s2f_case(jacobi1d FILE jacobi1d.c ARGS T=10 N=100 EXPECT 2940)
s2f_case(jacobi1d-no-steps FILE jacobi1d.c ARGS T=0 N=100 EXPECT 0)
s2f_case(jacobi1d-small FILE jacobi1d.c ARGS T=10 N=2 EXPECT 0)
s2f_case(jacobi1d-partial FILE jacobi1d.c ARGS T=10
         EXPECT_FILE jacobi1d-T10.@FE@.txt)

# trisolv: N (N - 1) (sub + mul) / 2 + N div
s2f_case(trisolv FILE trisolv.c ARGS N=100 EXPECT 10000)
s2f_case(trisolv-div4 FILE trisolv.c ARGS -w div=4 N=100 EXPECT 10300)
s2f_case(trisolv-rational FILE trisolv.c ARGS -w div=1/2 N=3 EXPECT 15/2)

# Union domains are counted without double counting the overlap.
s2f_case(union FILE union.c ARGS N=100 EXPECT 20)
s2f_case(union-overlap FILE union.c ARGS N=15 EXPECT 15)
s2f_case(union-small FILE union.c ARGS N=5 EXPECT 5)

# Strided loops.
s2f_case(stride-even FILE stride.c ARGS N=10 EXPECT 5)
s2f_case(stride-odd FILE stride.c ARGS N=11 EXPECT 6)

# Every SCoP of the file is counted.
s2f_case(two-scops FILE two_scops.c ARGS N=10 M=5 EXPECT 60)

# Integer arithmetic.
s2f_case(integer FILE integer.c ARGS N=50 EXPECT 50)
s2f_case(integer-count-int FILE integer.c ARGS --count-int N=50 EXPECT 200)

# Calls and weights.
s2f_case(calls FILE calls.c ARGS N=10 EXPECT 40)
s2f_case(calls-weights FILE calls.c ARGS -w div=4 -w sqrt=8 -w neg=1 N=10
         EXPECT 150)
s2f_case(calls-math-0 FILE calls.c ARGS -w math=0 N=10 EXPECT 20)
s2f_case(unknown-call FILE unknown_call.c ARGS N=10 EXPECT 10
         STDERR_MATCH "unknown function myfunc")
s2f_case(unknown-call-weight FILE unknown_call.c ARGS -w myfunc=5 N=10
         EXPECT 60)
s2f_case(math-include FILE math_include.c ARGS N=10 EXPECT 40)

# Unary minus, exponent literals, ?:.
s2f_case(expressions FILE expressions.c ARGS N=10 EXPECT 40)
s2f_case(expressions-cmp FILE expressions.c ARGS -w cmp=1 N=10 EXPECT 50)
s2f_case(expressions-fma FILE expressions.c ARGS --fma -w fma=1 N=10
         EXPECT 30)

# SCoP detection.
s2f_case(noscop FILE noscop.c ARGS N=10 EXIT 1 STDERR_MATCH "no SCoP found")
s2f_case(autodetect FILE noscop.c ARGS --autodetect N=10 EXPECT 10)

# Parameter errors.
s2f_case(unknown-param FILE gemm.c ARGS M=10 EXIT 2
         STDERR_MATCH "unknown parameter 'M'")
s2f_case(bad-value FILE gemm.c ARGS N=abc EXIT 2 STDERR_MATCH "not an integer")
s2f_case(fractional-value FILE gemm.c ARGS N=1.5 EXIT 2)
s2f_case(missing-equal FILE gemm.c ARGS N EXIT 2)
s2f_case(duplicate-param FILE gemm.c ARGS N=1 N=2 EXIT 2)
s2f_case(bad-weight FILE gemm.c ARGS -w add=x N=1 EXIT 1)
s2f_case(missing-file FILE does_not_exist.c EXIT 1)
s2f_case(jacobi1d-symbolic FILE jacobi1d.c EXPECT_FILE jacobi1d.@FE@.txt)
s2f_case(union-symbolic FILE union.c EXPECT_FILE union.@FE@.txt)
