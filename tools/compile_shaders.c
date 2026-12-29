/*
 * Offline shader compiler for GPUI's D3D11 renderer.
 *
 * gpui_renderer_d3d11's build script normally invokes fxc.exe from the Windows
 * SDK. When the SDK is not installed, the shaders can be precompiled with this
 * helper (which calls D3DCompile from the d3dcompiler_47.dll that ships with
 * Windows) and the crate can be pointed at the resulting .cso files through the
 * GPUI_SHADERS_DIR environment variable.
 *
 * Build (with MinGW-w64):
 *   gcc -O2 -o tools/shader_compiler.exe tools/compile_shaders.c -ld3dcompiler_47
 *
 * Usage:
 *   tools/shader_compiler.exe <shaders.hlsl> <output_dir> [debug: 0|1]
 */
#include <windows.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const char *MODULES[] = {
    "quad",           "opaque_quad",     "shadow",      "path_tile",
    "underline",      "monochrome_sprite", "subpixel_sprite", "polychrome_sprite",
};

static const char *STAGES[][2] = {
    {"vertex", "vs"},
    {"fragment", "ps"},
};

int main(int argc, char **argv) {
    const char *hlsl_path = argc > 1 ? argv[1] : "shaders.hlsl";
    const char *out_dir = argc > 2 ? argv[2] : ".";
    int debug = argc > 3 ? atoi(argv[3]) : 1;

    FILE *f = fopen(hlsl_path, "rb");
    if (!f) {
        fprintf(stderr, "error: cannot open '%s'\n", hlsl_path);
        return 1;
    }
    fseek(f, 0, SEEK_END);
    long size = ftell(f);
    fseek(f, 0, SEEK_SET);
    char *src = (char *)malloc((size_t)size);
    if (!src || fread(src, 1, (size_t)size, f) != (size_t)size) {
        fprintf(stderr, "error: cannot read '%s'\n", hlsl_path);
        return 1;
    }
    fclose(f);

    UINT flags = debug
        ? (D3DCOMPILE_DEBUG | D3DCOMPILE_SKIP_OPTIMIZATION)
        : D3DCOMPILE_OPTIMIZATION_LEVEL3;

    int count = 0;
    for (size_t m = 0; m < sizeof(MODULES) / sizeof(MODULES[0]); m++) {
        for (size_t s = 0; s < sizeof(STAGES) / sizeof(STAGES[0]); s++) {
            char entry[128];
            char profile[16];
            char out_path[1024];
            snprintf(entry, sizeof(entry), "%s_%s", MODULES[m], STAGES[s][0]);
            snprintf(profile, sizeof(profile), "%s_4_1", STAGES[s][1]);
            snprintf(out_path, sizeof(out_path), "%s/%s_%s.cso", out_dir, MODULES[m], STAGES[s][1]);

            ID3DBlob *code = NULL;
            ID3DBlob *errors = NULL;
            HRESULT hr = D3DCompile(
                src, (SIZE_T)size, hlsl_path, NULL, NULL, entry, profile, flags, 0, &code, &errors);
            if (errors) {
                const char *msg = (const char *)errors->lpVtbl->GetBufferPointer(errors);
                SIZE_T len = errors->lpVtbl->GetBufferSize(errors);
                if (FAILED(hr)) {
                    fprintf(stderr, "error compiling %s (%s):\n%.*s\n", entry, profile, (int)len, msg);
                }
                errors->lpVtbl->Release(errors);
            }
            if (FAILED(hr) || !code) {
                fprintf(stderr, "error: D3DCompile failed for %s (hr=0x%08lX)\n", entry, (unsigned long)hr);
                return 1;
            }
            FILE *out = fopen(out_path, "wb");
            if (!out) {
                fprintf(stderr, "error: cannot write '%s'\n", out_path);
                return 1;
            }
            fwrite(code->lpVtbl->GetBufferPointer(code), 1, code->lpVtbl->GetBufferSize(code), out);
            fclose(out);
            printf("compiled %-28s -> %s (%lu bytes)\n", entry, out_path,
                   (unsigned long)code->lpVtbl->GetBufferSize(code));
            code->lpVtbl->Release(code);
            count++;
        }
    }

    free(src);
    printf("done: %d shaders compiled\n", count);
    return 0;
}
