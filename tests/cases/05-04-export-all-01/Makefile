export
V=1
$(info [$(shell env | grep -c '^V=')][$(shell env | grep -c '^CC=')][$(shell env | grep -c '^MAKE=')][$(shell env | grep -c '^CURDIR=')])
all:;@env | grep -c '^CC='; env | grep -c '^V='; env | grep -c '^GNUMAKEFLAGS='
