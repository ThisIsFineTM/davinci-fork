#!/bin/sh
# Configure and build the C davinci. Extra arguments go to configure.
set -e
cd "$(dirname "$0")"

# A leading or trailing ':' in these makes gcc treat '.' as a system directory,
# which lets libltdl/config.h shadow ./config.h.
unset C_INCLUDE_PATH CPLUS_INCLUDE_PATH CPATH

# The sources predate C23, where "f()" means "f(void)".
CC="${CC:-gcc} -std=gnu17 -Wno-error=incompatible-pointer-types"
export CC

./configure "$@"
# Serial: the Makefile does not declare that davinci needs libdavinci.
make
