#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <stdio.h>

typedef int (*parakeet_capi_abi_version_fn)(void);
typedef void* (*parakeet_capi_load_fn)(const char*);
typedef void (*parakeet_capi_free_fn)(void*);

int main(int argc, char** argv) {
    if (argc < 2 || argc > 4) {
        fprintf(stderr, "usage: %s <parakeet.dll> [dependency-dir] [gguf]\n",
                argv[0]);
        return 2;
    }

    if (argc >= 3 && !SetDllDirectoryA(argv[2])) {
        fprintf(stderr, "SetDllDirectoryA failed: %lu\n", GetLastError());
        return 3;
    }

    HMODULE dll = LoadLibraryA(argv[1]);
    if (!dll) {
        fprintf(stderr, "LoadLibraryA failed: %lu\n", GetLastError());
        return 4;
    }

    FARPROC symbol = GetProcAddress(dll, "parakeet_capi_abi_version");
    if (!symbol) {
        fprintf(stderr, "GetProcAddress failed: %lu\n", GetLastError());
        FreeLibrary(dll);
        return 5;
    }

    parakeet_capi_abi_version_fn abi_version =
        (parakeet_capi_abi_version_fn)symbol;
    printf("parakeet_capi_abi_version=%d\n", abi_version());

    if (argc == 4) {
        FARPROC load_symbol = GetProcAddress(dll, "parakeet_capi_load");
        FARPROC free_symbol = GetProcAddress(dll, "parakeet_capi_free");
        if (!load_symbol || !free_symbol) {
            fprintf(stderr, "required load/free symbol missing: %lu\n",
                    GetLastError());
            FreeLibrary(dll);
            return 6;
        }

        parakeet_capi_load_fn load = (parakeet_capi_load_fn)load_symbol;
        parakeet_capi_free_fn free_ctx = (parakeet_capi_free_fn)free_symbol;
        void* ctx = load(argv[3]);
        if (!ctx) {
            fprintf(stderr, "parakeet_capi_load returned NULL\n");
            FreeLibrary(dll);
            return 7;
        }
        printf("parakeet_capi_load=ok\n");
        free_ctx(ctx);
    }

    FreeLibrary(dll);
    return 0;
}
