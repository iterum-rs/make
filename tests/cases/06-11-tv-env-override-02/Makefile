ifdef G
FOO = file
endif
ifdef GO
override FOO = ovr
endif
all: ; @echo [$(FOO)] [$$FOO] [$(origin FOO)]
all: FOO = bar
