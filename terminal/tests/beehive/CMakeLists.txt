cmake_minimum_required(VERSION 3.19)
project(beehive C)

set(HEADERS "" CACHE STRING "Where terminal/pages.h and weivel's own headers are")
set(CMAKE_C_STANDARD 11)
set(CMAKE_WINDOWS_EXPORT_ALL_SYMBOLS ON)
set(CMAKE_RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin")
set(CMAKE_LIBRARY_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin")

add_library(beehive SHARED beehive.c)
target_include_directories(beehive PRIVATE include ${HEADERS})
