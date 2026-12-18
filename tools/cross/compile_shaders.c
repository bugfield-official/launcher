/* Compiles GPUI's Direct3D 11 shaders to the .cso files its build takes from
 * GPUI_SHADERS_DIR, with d3dcompiler_47.dll: run it on Windows, or under Wine on Linux.
 *
 *   compile_shaders <shaders.hlsl> <output dir> <module>...
 *
 * Each module gives <module>_vertex (vs_4_1) -> <module>_vs.cso and
 * <module>_fragment (ps_4_1) -> <module>_ps.cso, optimised like a release build. */
#define COBJMACROS
#include <windows.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include <stdlib.h>

static char *read_all(const char *path, size_t *len) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    char *data = malloc((size_t)n);
    if (data && fread(data, 1, (size_t)n, f) != (size_t)n) { free(data); data = NULL; }
    fclose(f);
    *len = (size_t)n;
    return data;
}

static int compile(pD3DCompile d3d_compile, const char *source, size_t len, const char *name,
                   const char *module, const char *stage, const char *profile, const char *suffix,
                   const char *out_dir) {
    char entry[128], out_path[1024];
    snprintf(entry, sizeof entry, "%s_%s", module, stage);
    snprintf(out_path, sizeof out_path, "%s\\%s_%s.cso", out_dir, module, suffix);
    ID3DBlob *code = NULL, *errors = NULL;
    HRESULT hr = d3d_compile(source, len, name, NULL, NULL, entry, profile,
                             D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &code, &errors);
    if (FAILED(hr)) {
        fprintf(stderr, "%s: 0x%08lx %s\n", entry, (unsigned long)hr,
                errors ? (const char *)ID3D10Blob_GetBufferPointer(errors) : "");
        return 1;
    }
    FILE *out = fopen(out_path, "wb");
    if (!out) { fprintf(stderr, "cannot write %s\n", out_path); return 1; }
    fwrite(ID3D10Blob_GetBufferPointer(code), 1, ID3D10Blob_GetBufferSize(code), out);
    fclose(out);
    ID3D10Blob_Release(code);
    if (errors) ID3D10Blob_Release(errors);
    printf("%s\n", out_path);
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 4) {
        fprintf(stderr, "usage: compile_shaders <shaders.hlsl> <output dir> <module>...\n");
        return 2;
    }
    HMODULE dll = LoadLibraryA("d3dcompiler_47.dll");
    pD3DCompile d3d_compile = dll ? (pD3DCompile)(void *)GetProcAddress(dll, "D3DCompile") : NULL;
    if (!d3d_compile) { fprintf(stderr, "d3dcompiler_47.dll has no D3DCompile\n"); return 1; }
    size_t len;
    char *source = read_all(argv[1], &len);
    if (!source) { fprintf(stderr, "cannot read %s\n", argv[1]); return 1; }
    int failed = 0;
    for (int i = 3; i < argc; i++) {
        failed |= compile(d3d_compile, source, len, argv[1], argv[i], "vertex", "vs_4_1", "vs", argv[2]);
        failed |= compile(d3d_compile, source, len, argv[1], argv[i], "fragment", "ps_4_1", "ps", argv[2]);
    }
    free(source);
    return failed;
}
