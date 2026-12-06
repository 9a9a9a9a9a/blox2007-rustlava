.PHONY: windows linux test clean

WIN_CXX := x86_64-w64-mingw32-g++-posix
WIN_CC  := x86_64-w64-mingw32-gcc-posix
WIN_RC  := x86_64-w64-mingw32-windres

LIN_CXX := g++
LIN_CC  := gcc

BUILD_DIR := build
WIN_OBJ   := $(BUILD_DIR)/win
LIN_OBJ   := $(BUILD_DIR)/linux
TEST_OBJ  := $(BUILD_DIR)/test

ZLIB_CORE_SRCS := \
	third_party/zlib/adler32.c \
	third_party/zlib/crc32.c \
	third_party/zlib/inffast.c \
	third_party/zlib/inflate.c \
	third_party/zlib/inftrees.c \
	third_party/zlib/zutil.c

MINIZIP_SRCS := \
	third_party/zlib/ioapi.c \
	third_party/zlib/unzip.c

CORE_SRCS := $(sort $(wildcard src/core/*.cpp))
UI_COMMON_SRCS := $(sort $(wildcard src/ui/common_*.cpp))
WIN_PLAT_SRCS := $(sort $(wildcard src/platform/*_win.cpp) $(wildcard src/ui/*_win.cpp))
LIN_PLAT_SRCS := $(sort $(wildcard src/platform/*_linux.cpp) $(wildcard src/ui/*_linux.cpp))
MAIN_SRC := src/main.cpp
TEST_SRCS := $(sort $(wildcard tests/*.cpp))

DEFAULT_BASE_URL ?=
BASE_URL_DEFINE := $(if $(DEFAULT_BASE_URL),-DBLOX2007_DEFAULT_BASE_URL=\"$(DEFAULT_BASE_URL)\",)

COMMON_CXXFLAGS := -std=c++17 -O2 -Wall -Wextra -Wno-unused-parameter -Isrc -Ithird_party/zlib $(BASE_URL_DEFINE)

WIN_CXXFLAGS := $(COMMON_CXXFLAGS) -D_WIN32_WINNT=0x0601 -DWINVER=0x0601 -DUNICODE -D_UNICODE -DNOMINMAX
WIN_CFLAGS   := -O2 -Ithird_party/zlib -DNOUNCRYPT
WIN_LDFLAGS  := -static -static-libgcc -static-libstdc++ -municode -mwindows
WIN_LIBS     := -lwinhttp -lcrypt32 -ladvapi32 -lgdi32 -lgdiplus -luxtheme -lcomctl32 -lole32 -luuid -lshell32 -lshlwapi -luser32 -lpsapi

LIN_PKG_CFLAGS := $(shell pkg-config --cflags x11 xft xrender fontconfig libcurl zlib 2>/dev/null)
LIN_PKG_LIBS   := $(shell pkg-config --libs x11 xft xrender fontconfig libcurl zlib 2>/dev/null)
LIN_CXXFLAGS := $(COMMON_CXXFLAGS) $(LIN_PKG_CFLAGS) -pthread
LIN_CFLAGS   := -O2 -Ithird_party/zlib -DNOUNCRYPT -DUSE_FILE32API
LIN_LDFLAGS  := -pthread
LIN_LIBS     := $(LIN_PKG_LIBS) -lXext

WIN_OBJS := \
	$(patsubst %.c,$(WIN_OBJ)/%.o,$(ZLIB_CORE_SRCS) $(MINIZIP_SRCS)) \
	$(patsubst %.cpp,$(WIN_OBJ)/%.o,$(CORE_SRCS) $(UI_COMMON_SRCS) $(WIN_PLAT_SRCS) $(MAIN_SRC)) \
	$(WIN_OBJ)/res/launcher.res

LIN_OBJS := \
	$(patsubst %.c,$(LIN_OBJ)/%.o,$(MINIZIP_SRCS)) \
	$(patsubst %.cpp,$(LIN_OBJ)/%.o,$(CORE_SRCS) $(UI_COMMON_SRCS) $(LIN_PLAT_SRCS) $(MAIN_SRC))

TEST_OBJS := \
	$(patsubst %.c,$(TEST_OBJ)/%.o,$(MINIZIP_SRCS)) \
	$(patsubst %.cpp,$(TEST_OBJ)/%.o,$(CORE_SRCS) $(UI_COMMON_SRCS) $(filter-out src/ui/%,$(LIN_PLAT_SRCS)) $(TEST_SRCS))

windows: $(BUILD_DIR)/Blox2007Launcher.exe

linux: $(BUILD_DIR)/blox2007-launcher

test: $(BUILD_DIR)/launcher_tests
	./$(BUILD_DIR)/launcher_tests

$(BUILD_DIR)/Blox2007Launcher.exe: $(WIN_OBJS)
	@mkdir -p $(dir $@)
	$(WIN_CXX) $(WIN_LDFLAGS) -o $@ $^ $(WIN_LIBS)
	x86_64-w64-mingw32-strip $@

$(WIN_OBJ)/%.o: %.c
	@mkdir -p $(dir $@)
	$(WIN_CC) $(WIN_CFLAGS) -c -o $@ $<

$(WIN_OBJ)/%.o: %.cpp
	@mkdir -p $(dir $@)
	$(WIN_CXX) $(WIN_CXXFLAGS) -c -o $@ $<

$(WIN_OBJ)/res/launcher.res: res/launcher.rc res/app.ico res/app.manifest
	@mkdir -p $(dir $@)
	$(WIN_RC) -Ires -O coff -o $@ $<

$(BUILD_DIR)/blox2007-launcher: $(LIN_OBJS)
	@mkdir -p $(dir $@)
	$(LIN_CXX) $(LIN_LDFLAGS) -o $@ $^ $(LIN_LIBS)
	strip $@

$(LIN_OBJ)/%.o: %.c
	@mkdir -p $(dir $@)
	$(LIN_CC) $(LIN_CFLAGS) -c -o $@ $<

$(LIN_OBJ)/%.o: %.cpp
	@mkdir -p $(dir $@)
	$(LIN_CXX) $(LIN_CXXFLAGS) -c -o $@ $<

$(BUILD_DIR)/launcher_tests: $(TEST_OBJS)
	@mkdir -p $(dir $@)
	$(LIN_CXX) $(LIN_LDFLAGS) -o $@ $^ -lcurl -lz

$(TEST_OBJ)/%.o: %.c
	@mkdir -p $(dir $@)
	$(LIN_CC) $(LIN_CFLAGS) -c -o $@ $<

$(TEST_OBJ)/%.o: %.cpp
	@mkdir -p $(dir $@)
	$(LIN_CXX) $(LIN_CXXFLAGS) -DBLOX2007_TESTING -c -o $@ $<

clean:
	rm -rf $(BUILD_DIR)
