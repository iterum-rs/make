all: foo.x sub/bar.x
%.x: %.in
	cp $< $@; echo "generic stem=$* dir=$(@D) file=$(@F)"
f%.x: f%.in
	cp $< $@; echo "specific stem=$*"
