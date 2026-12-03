# The demo workspace's C app: the word counter, its statistics library and
# their tests, one CTest test per case. Configure and test with:
#   cmake -S . -B build && cmake --build build && ctest --test-dir build
cmake_minimum_required(VERSION 3.16)
project(wordcount C)

set(CMAKE_C_STANDARD 11)
add_compile_options(-Wall)

add_executable(wordcount wordcount.c)
add_library(stats STATIC stats.c)
add_executable(test_stats test_stats.c)
target_link_libraries(test_stats PRIVATE stats)

enable_testing()
foreach(name counts_words mean_length_of_two_words opt_in_failure)
  add_test(NAME ${name} COMMAND test_stats ${name})
endforeach()
