cmake_minimum_required(VERSION 3.25 FATAL_ERROR)

project(glassdeck-astc-native LANGUAGES CXX VERSION 1.0.0)

set(CMAKE_CXX_STANDARD 17)

find_package(astcenc REQUIRED)

# The same wrapper over each of astcenc's cores; glassdeck-astc loads the fastest this CPU runs.
foreach(isa sse41 avx2)
    add_library(glassdeck_astc_${isa} SHARED src/glassdeck_astc.cpp src/glassdeck_astc.h)
    target_include_directories(glassdeck_astc_${isa} PUBLIC src)
    target_link_libraries(glassdeck_astc_${isa} PRIVATE astcenc::${isa})
    target_compile_definitions(glassdeck_astc_${isa} PRIVATE GD_ASTC_PRODUCER)
    install(TARGETS glassdeck_astc_${isa} RUNTIME DESTINATION bin LIBRARY DESTINATION bin)
endforeach()
if(SILO_RUNTIME_LIBRARIES)
    install(FILES ${SILO_RUNTIME_LIBRARIES} DESTINATION bin)
endif()
