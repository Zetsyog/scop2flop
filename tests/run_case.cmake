# Run one scop2flop regression case.
#   EXE          scop2flop executable
#   FRONTEND     clan or pet
#   FILE         input source
#   ARGS         extra arguments, separated by '|'
#   EXIT         expected exit status (default 0)
#   EXPECT       expected stdout (without the trailing newline), or
#   EXPECT_FILE  file holding the expected stdout
#   STDERR_MATCH optional regular expression stderr must match

if(NOT DEFINED EXIT)
  set(EXIT 0)
endif()
set(args "")
if(DEFINED ARGS AND NOT ARGS STREQUAL "")
  string(REPLACE "|" ";" args "${ARGS}")
endif()

execute_process(
  COMMAND ${EXE} -f ${FRONTEND} ${FILE} ${args}
  OUTPUT_VARIABLE out
  ERROR_VARIABLE err
  RESULT_VARIABLE rc)
string(REGEX REPLACE "\n$" "" out "${out}")

set(failed FALSE)
if(NOT rc STREQUAL "${EXIT}")
  message(SEND_ERROR "exit status: expected ${EXIT}, got ${rc}")
  set(failed TRUE)
endif()
if(DEFINED EXPECT_FILE)
  file(READ "${EXPECT_FILE}" EXPECT)
  string(REGEX REPLACE "\n$" "" EXPECT "${EXPECT}")
endif()
if(DEFINED EXPECT AND NOT out STREQUAL "${EXPECT}")
  message(SEND_ERROR "stdout:\n  expected: ${EXPECT}\n  got:      ${out}")
  set(failed TRUE)
endif()
if(DEFINED STDERR_MATCH AND NOT err MATCHES "${STDERR_MATCH}")
  message(SEND_ERROR "stderr does not match '${STDERR_MATCH}'")
  set(failed TRUE)
endif()
if(failed)
  message(STATUS "command: ${EXE} -f ${FRONTEND} ${FILE} ${args}")
  message(STATUS "stderr:\n${err}")
endif()
