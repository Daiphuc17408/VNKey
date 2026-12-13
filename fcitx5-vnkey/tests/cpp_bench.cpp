#include "vnkey_input_context.hpp"

#include <algorithm>
#include <chrono>
#include <cstdint>
#include <fstream>
#include <iostream>
#include <sstream>
#include <string>
#include <sys/resource.h>
#include <vector>

namespace {

class BenchSink final : public vnkey::ActionSink {
public:
    void commitString(const std::string &text) override { lastCommitSize_ = text.size(); }
    void updatePreedit(const std::string &text, std::size_t cursor) override {
        lastPreeditSize_ = text.size() + cursor;
    }
    void clearPreedit() override { lastPreeditSize_ = 0; }
    void forwardKey() override {}
    void consumeKey() override {}

    volatile std::size_t lastCommitSize_ = 0;
    volatile std::size_t lastPreeditSize_ = 0;
};

std::uint64_t readRssKb() {
    std::ifstream in("/proc/self/status");
    std::string line;
    while (std::getline(in, line)) {
        if (line.rfind("VmRSS:", 0) == 0) {
            std::istringstream iss(line.substr(6));
            std::uint64_t val = 0;
            iss >> val;
            return val;
        }
    }
    return 0;
}

std::pair<std::uint64_t, std::uint64_t> readIoBytes() {
    std::ifstream in("/proc/self/io");
    std::string line;
    std::uint64_t r = 0, w = 0;
    while (std::getline(in, line)) {
        if (line.rfind("read_bytes:", 0) == 0) {
            r = std::stoull(line.substr(11));
        } else if (line.rfind("write_bytes:", 0) == 0) {
            w = std::stoull(line.substr(12));
        }
    }
    return {r, w};
}

double cpuMs(const rusage &start, const rusage &end) {
    double u = (end.ru_utime.tv_sec - start.ru_utime.tv_sec) * 1000.0 +
               (end.ru_utime.tv_usec - start.ru_utime.tv_usec) / 1000.0;
    double s = (end.ru_stime.tv_sec - start.ru_stime.tv_sec) * 1000.0 +
               (end.ru_stime.tv_usec - start.ru_stime.tv_usec) / 1000.0;
    return u + s;
}

} // namespace

int main() {
    constexpr std::size_t kWarmup = 5000;
    constexpr std::size_t kEvents = 100000;
    const std::string phrase = "vieetj nam quee huowng ";

    vnkey::EngineOwner engine;
    if (!engine.init()) {
        std::cerr << "engine.init() failed\n";
        return 1;
    }
    vnkey::ContextWrapper ctx;
    if (!ctx.init(engine.handle())) {
        std::cerr << "ctx.init() failed\n";
        return 1;
    }

    std::vector<VnkeyKeyEvent> events;
    events.reserve(kEvents);
    for (std::size_t i = 0; i < kEvents; ++i) {
        char ch = phrase[i % phrase.size()];
        VnkeyKeyEvent ev{};
        if (ch == ' ') {
            ev.key_code = VNKEY_KEY_SPACE;
            ev.unicode_scalar = 0x20;
            ev.raw_code = 0x20;
        } else {
            ev.key_code = VNKEY_KEY_CHAR;
            ev.unicode_scalar = static_cast<std::uint32_t>(ch);
            ev.raw_code = static_cast<std::uint32_t>(ch);
        }
        events.push_back(ev);
    }

    BenchSink sink;
    for (std::size_t i = 0; i < kWarmup; ++i) {
        (void)ctx.processKey(events[i % events.size()], sink);
    }

    rusage ruBefore{}, ruAfter{};
    getrusage(RUSAGE_SELF, &ruBefore);
    auto ioBefore = readIoBytes();
    std::vector<std::uint64_t> latencies;
    latencies.reserve(kEvents);

    auto tStart = std::chrono::steady_clock::now();
    for (std::size_t i = 0; i < kEvents; ++i) {
        auto t0 = std::chrono::steady_clock::now();
        (void)ctx.processKey(events[i], sink);
        auto t1 = std::chrono::steady_clock::now();
        latencies.push_back(
            static_cast<std::uint64_t>(std::chrono::duration_cast<std::chrono::nanoseconds>(t1 - t0).count()));
    }
    auto tEnd = std::chrono::steady_clock::now();
    auto ioAfter = readIoBytes();
    getrusage(RUSAGE_SELF, &ruAfter);

    std::sort(latencies.begin(), latencies.end());
    auto totalNs = std::chrono::duration_cast<std::chrono::nanoseconds>(tEnd - tStart).count();
    double throughput = static_cast<double>(kEvents) / (static_cast<double>(totalNs) / 1e9);

    std::cout << "[cpp-adapter] events=" << kEvents
              << " p50=" << latencies[kEvents * 50 / 100] << "ns"
              << " p95=" << latencies[kEvents * 95 / 100] << "ns"
              << " p99=" << latencies[kEvents * 99 / 100] << "ns"
              << " throughput=" << static_cast<std::uint64_t>(throughput) << " ev/s"
              << " cpu_ms=" << cpuMs(ruBefore, ruAfter)
              << " rss=" << readRssKb() << " KiB"
              << " io_delta=(" << (ioAfter.first - ioBefore.first) << ", "
              << (ioAfter.second - ioBefore.second) << ") bytes\n";
    return 0;
}
