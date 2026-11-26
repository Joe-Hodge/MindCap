// Utility for ASR GPU contention experiments.
//
// Allocates N MiB of CUDA device memory, touches it, then sleeps.
// This simulates resident GPU memory pressure while another benchmark runs.
// It does not simulate LLM compute contention.

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <thread>

#include <cuda_runtime.h>

__global__ void touch(unsigned char* ptr, size_t bytes) {
    const size_t idx = blockIdx.x * blockDim.x + threadIdx.x;
    const size_t stride = blockDim.x * gridDim.x;
    for (size_t i = idx; i < bytes; i += stride) {
        ptr[i] = static_cast<unsigned char>(i);
    }
}

int main(int argc, char** argv) {
    if (argc < 2 || argc > 3) {
        std::fprintf(stderr, "usage: %s <mib_to_hold> [seconds]\n", argv[0]);
        return 2;
    }

    const size_t mib = static_cast<size_t>(std::strtoull(argv[1], nullptr, 10));
    const int seconds = argc == 3 ? std::atoi(argv[2]) : 120;
    const size_t bytes = mib * 1024ULL * 1024ULL;

    unsigned char* device = nullptr;
    cudaError_t err = cudaMalloc(reinterpret_cast<void**>(&device), bytes);
    if (err != cudaSuccess) {
        std::fprintf(
            stderr,
            "cudaMalloc(%zu MiB) failed: %s\n",
            mib,
            cudaGetErrorString(err));
        return 1;
    }

    touch<<<256, 256>>>(device, bytes);
    err = cudaDeviceSynchronize();
    if (err != cudaSuccess) {
        std::fprintf(stderr, "touch failed: %s\n", cudaGetErrorString(err));
        cudaFree(device);
        return 1;
    }

    std::printf("holding %zu MiB for %d seconds\n", mib, seconds);
    std::fflush(stdout);
    std::this_thread::sleep_for(std::chrono::seconds(seconds));

    cudaFree(device);
    return 0;
}
