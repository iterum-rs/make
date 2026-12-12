export export = 1
export override = 2
override export = 3
override define = 4
export private = 5
private private = 6
private export = 7
unexport export = 8
$(info [$(export)] [$(override)] [$(define)] [$(private)])
$(foreach v,export override define private,$(info $v $(origin $v)))
all:;@:
