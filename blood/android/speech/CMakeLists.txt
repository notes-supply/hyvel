# Hex's two speech engines as one library, libspeech.so: Whisper and Parakeet each bring a copy of the same ggml, and here
# they share one. Its kernels are built twice, for any phone and for chips with dot products, and `pick.cpp` chooses.
# Sources, hashes and patches are those of the old app's library, read from its own CMakeLists.txt.
cmake_minimum_required(VERSION 3.22)
project(speech LANGUAGES C CXX)
include(FetchContent)
set(hex ${CMAKE_CURRENT_LIST_DIR}/../../../third_party/hex/cpp)
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${hex}/CMakeLists.txt)
file(READ ${hex}/CMakeLists.txt pins)
string(REGEX MATCHALL "https://codeload[^\n]+" urls "${pins}")
string(REGEX MATCHALL "SHA256=[0-9a-f]+" sums "${pins}")
find_program(PATCH patch REQUIRED)
# fetch NAME INDEX PATCH...
function(fetch name index)
    list(GET urls ${index} url)
    list(GET sums ${index} sum)
    foreach(p IN LISTS ARGN)
        list(APPEND patches COMMAND ${PATCH} -p1 -N -t -F0 -i ${hex}/${p}.patch)
    endforeach()
    FetchContent_Declare(${name} URL ${url} URL_HASH ${sum} TLS_VERIFY ON PATCH_COMMAND true ${patches})
    FetchContent_MakeAvailable(${name})
endfunction()

set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(CMAKE_C_VISIBILITY_PRESET hidden)
set(CMAKE_CXX_VISIBILITY_PRESET hidden)
set(CMAKE_VISIBILITY_INLINES_HIDDEN ON)
# Static destructors would run when a process ends by itself, which one on Android never does.
add_compile_options(-ffunction-sections -fdata-sections $<$<COMPILE_LANGUAGE:CXX>:-fno-c++-static-destructors>)
foreach(off BUILD_SHARED_LIBS GGML_NATIVE GGML_OPENMP GGML_LLAMAFILE GGML_CCACHE WHISPER_BUILD_TESTS WHISPER_BUILD_EXAMPLES WHISPER_BUILD_SERVER
        TRANSCRIBE_BUILD_TESTS TRANSCRIBE_BUILD_EXAMPLES TRANSCRIBE_BUILD_TOOLS TRANSCRIBE_USE_SYSTEM_BLAS TRANSCRIBE_INSTALL)
    set(${off} OFF CACHE BOOL "" FORCE)
endforeach()
set(GGML_CPU_ARM_ARCH armv8-a CACHE STRING "" FORCE)
fetch(transcribe_cpp 1 ggml-no-debugger transcribe-parakeet-only)
# It looks for its header in the project that has it.
get_target_property(dir transcribe SOURCE_DIR)
target_include_directories(transcribe PUBLIC ${dir}/../include)
# It finds that one's ggml, and brings none of its own.
fetch(whisper_cpp 0 whisper-state-timings whisper-threadpool whisper-language-choice)

# The kernels once more, for the better chips.
get_target_property(dir ggml-cpu SOURCE_DIR)
get_target_property(files ggml-cpu SOURCES)
list(TRANSFORM files PREPEND ${dir}/ REGEX "^[^/]")
add_library(ggml-cpu-dot STATIC ${files})
foreach(p INCLUDE_DIRECTORIES COMPILE_DEFINITIONS C_STANDARD CXX_STANDARD CXX_EXTENSIONS)
    get_target_property(v ggml-cpu ${p})
    set_target_properties(ggml-cpu-dot PROPERTIES ${p} "${v}")
endforeach()
get_property(v DIRECTORY ${dir} PROPERTY COMPILE_DEFINITIONS)
target_compile_definitions(ggml-cpu-dot PRIVATE ${v})
target_link_libraries(ggml-cpu-dot PRIVATE ggml-base)
target_compile_options(ggml-cpu-dot PRIVATE -march=armv8.2-a+dotprod+fp16)
# On arm64 only chips with dot products gain from weights laid out anew.
get_target_property(v ggml-cpu COMPILE_DEFINITIONS)
list(REMOVE_ITEM v GGML_USE_CPU_REPACK)
set_target_properties(ggml-cpu PROPERTIES COMPILE_DEFINITIONS "${v}")


# Nothing is thrown in the kernels.
foreach(t ggml-cpu ggml-cpu-dot)
    target_compile_options(${t} PRIVATE -fno-unwind-tables -fno-asynchronous-unwind-tables $<$<COMPILE_LANGUAGE:CXX>:-fno-exceptions>)
endforeach()

# What isn't a kernel builds graphs, reads files and picks words, but for Parakeet's own decoder and both ways to hear pitch.
foreach(t whisper transcribe ggml ggml-base)
    target_compile_options(${t} PRIVATE -Os)
endforeach()
get_target_property(src transcribe SOURCE_DIR)
set_source_files_properties(${src}/arch/parakeet/decoder.cpp ${src}/transcribe-mel.cpp TARGET_DIRECTORY transcribe PROPERTIES COMPILE_OPTIONS -O3)

# leave_out(FILE BODY NAME...): in this file of the kernels, a call of each of these functions, which it doesn't define, becomes BODY.
function(leave_out file body)
    set(text "")
    foreach(header ggml-cpu-impl.h ggml-cpu.h ops.h unary-ops.h binary-ops.h llamafile/sgemm.h)
        string(APPEND text "#include \"${header}\"\n")
    endforeach()
    foreach(name IN LISTS ARGN)
        string(APPEND text "#define ${name}(...) ${body}\n")
    endforeach()
    file(CONFIGURE OUTPUT ${file}.h CONTENT "${text}")
    set_source_files_properties(${dir}/ggml-cpu/${file} TARGET_DIRECTORY ggml-cpu ggml-cpu-dot PROPERTIES COMPILE_OPTIONS "-include;${CMAKE_CURRENT_BINARY_DIR}/${file}.h")
endfunction()
# What no model here computes. Nothing in the library can ask for it: the check at the end says so.
set(ops acc add1 add_id add_rel_pos arange argmax argsort clamp col2im_1d conv_3d conv_transpose_1d conv_transpose_2d cos count_equal
    cross_entropy_loss cumsum custom diag diag_mask_inf diag_mask_zero div dsv4_hc_comb dsv4_hc_post dsv4_hc_pre flash_attn_back
    gated_delta_net get_rel_pos get_rows_back group_norm im2col_3d l2_norm leaky_relu lightning_indexer map_custom2 map_custom3
    opt_step_adamw opt_step_sgd out_prod pad_reflect_1d pool_1d pool_2d pool_2d_back repeat repeat_back rms_norm rms_norm_back roll
    rope rope_back rwkv_wkv6 rwkv_wkv7 set silu_back sin solve_tri ssm_conv ssm_scan sub sum sum_rows timestep_embedding top_k
    tri upscale win_part win_unpart)
set(unary abs sgn neg step hardsigmoid hardswish exp expm1 softplus floor ceil round trunc xielu)
set(others cross_entropy_loss_back gla glu im2col_back_f32 soft_max_ext_back)
list(TRANSFORM ops PREPEND ggml_compute_forward_ OUTPUT_VARIABLE calls)
list(TRANSFORM others PREPEND ggml_compute_forward_)
leave_out(ggml-cpu.c "GGML_ABORT(\"left out\")" ${calls} ${others})
list(TRANSFORM unary PREPEND ggml_compute_forward_ OUTPUT_VARIABLE calls)
leave_out(ops.cpp "GGML_ABORT(\"left out\")" ${calls})
file(APPEND ${CMAKE_CURRENT_BINARY_DIR}/ggml-cpu.c.h "extern int parakeet_computes;\n#define llamafile_sgemm(...) (parakeet_computes && (llamafile_sgemm)(__VA_ARGS__))\n")
set_source_files_properties(${hex}/hexenglish.cpp PROPERTIES COMPILE_DEFINITIONS Java_ly_anoma_hex_speech_Parakeet_decode=Java_parakeet_decode)
# No other chip's way to lay out weights either.
leave_out(repack.cpp 0 ggml_cpu_has_avx2 ggml_cpu_has_avx512 ggml_cpu_has_sve ggml_cpu_has_matmul_int8 ggml_cpu_has_vxe ggml_cpu_has_riscv_v)

# Every name that a build of the kernels gives, also those of templates, gets its ending. Otherwise the linker would take
# one of two for both, and an old chip could meet an instruction it doesn't have.
function(name_apart lib ending)
    add_custom_command(OUTPUT ${ending}.a DEPENDS ${lib} VERBATIM COMMAND sh -c
        "${CMAKE_NM} --defined-only --extern-only --format=just-symbols $<TARGET_FILE:${lib}> | grep -v ':$' | grep . | sort -u | sed 's/.*/& &_${ending}/' > ${ending}.txt && ${CMAKE_OBJCOPY} --redefine-syms=${ending}.txt $<TARGET_FILE:${lib}> ${ending}.a")
endfunction()
name_apart(ggml-cpu any)
name_apart(ggml-cpu-dot dot)

add_library(speech SHARED ${hex}/hexspeech.cpp ${hex}/hexenglish.cpp pick.cpp any.a dot.a)
target_compile_features(speech PRIVATE cxx_std_17)
foreach(t whisper transcribe ggml ggml-base ggml-cpu)
    target_include_directories(speech PRIVATE $<TARGET_PROPERTY:${t},INTERFACE_INCLUDE_DIRECTORIES>)
endforeach()
add_dependencies(speech whisper transcribe)
target_link_libraries(speech PRIVATE -Wl,--start-group $<TARGET_FILE:whisper> $<TARGET_FILE:transcribe> $<TARGET_FILE:ggml> $<TARGET_FILE:ggml-base>
    ${CMAKE_CURRENT_BINARY_DIR}/any.a ${CMAKE_CURRENT_BINARY_DIR}/dot.a -Wl,--end-group android log)
target_link_options(speech PRIVATE -Wl,--gc-sections,--icf=all,--exclude-libs,ALL,--pack-dyn-relocs=android+relr)
# An operation is left out for good only if nothing that would ask for it was linked.
list(JOIN ops "|" ops)
list(JOIN unary "|" unary)
set(asks "ggml_(${ops}|${unary}|interpolate|gated_linear_attn|[a-z]*glu|im2col_back|soft_max_ext_back)(_ext|_multi|_custom|_split|_direct|_p0|_[1-4]d)?(_inplace)?$")
add_custom_command(TARGET speech POST_BUILD VERBATIM COMMAND sh -c "! ${CMAKE_NM} $<TARGET_FILE:speech> | grep -E ' ${asks}'")
add_custom_command(TARGET speech POST_BUILD VERBATIM COMMAND ${CMAKE_COMMAND} -DNM=${CMAKE_NM} -DLIB=$<TARGET_FILE:speech> -P ${hex}/check-imports.cmake)
