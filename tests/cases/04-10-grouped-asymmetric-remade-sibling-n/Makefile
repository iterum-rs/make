$(shell touch -d "2020-01-01" a; rm -f b c d)
a b &: ; touch a b; echo AB
b c &: d ; touch b c; echo BC
d: ; touch d
