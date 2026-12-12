$(shell touch 'a*b' axb 'q?')
all: a\*b q\? nomatch\* ; @echo "[$^]"
nomatch\*: ; @echo made $@
