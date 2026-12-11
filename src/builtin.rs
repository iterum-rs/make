//! Built-in variables and implicit rules, copied from the output of `make -p -f /dev/null` (GNU make 4.4.1).

/// Default variables (all recursive).
pub const VARS: &[(&str, &str)] = &[
    ("PREPROCESS.S", "$(CPP) $(CPPFLAGS)"),
    ("COMPILE.m", "$(OBJC) $(OBJCFLAGS) $(CPPFLAGS) $(TARGET_ARCH) -c"),
    ("ARFLAGS", "-rv"),
    ("AS", "as"),
    ("AR", "ar"),
    ("OBJC", "cc"),
    ("LINK.S", "$(CC) $(ASFLAGS) $(CPPFLAGS) $(LDFLAGS) $(TARGET_MACH)"),
    ("LINK.s", "$(CC) $(ASFLAGS) $(LDFLAGS) $(TARGET_MACH)"),
    ("COFLAGS", ""),
    ("COMPILE.mod", "$(M2C) $(M2FLAGS) $(MODFLAGS) $(TARGET_ARCH)"),
    ("LINK.o", "$(CC) $(LDFLAGS) $(TARGET_ARCH)"),
    ("TEXI2DVI", "texi2dvi"),
    ("LEX.l", "$(LEX) $(LFLAGS) -t"),
    ("COMPILE.c", "$(CC) $(CFLAGS) $(CPPFLAGS) $(TARGET_ARCH) -c"),
    ("LINK.f", "$(FC) $(FFLAGS) $(LDFLAGS) $(TARGET_ARCH)"),
    ("TANGLE", "tangle"),
    ("PREPROCESS.F", "$(FC) $(FFLAGS) $(CPPFLAGS) $(TARGET_ARCH) -F"),
    ("M2C", "m2c"),
    ("COMPILE.p", "$(PC) $(PFLAGS) $(CPPFLAGS) $(TARGET_ARCH) -c"),
    ("COMPILE.cpp", "$(COMPILE.cc)"),
    ("TEX", "tex"),
    ("F77FLAGS", "$(FFLAGS)"),
    ("COMPILE.def", "$(M2C) $(M2FLAGS) $(DEFFLAGS) $(TARGET_ARCH)"),
    ("CTANGLE", "ctangle"),
    ("COMPILE.C", "$(COMPILE.cc)"),
    ("YACC.m", "$(YACC) $(YFLAGS)"),
    ("LINK.C", "$(LINK.cc)"),
    ("LINK.c", "$(CC) $(CFLAGS) $(CPPFLAGS) $(LDFLAGS) $(TARGET_ARCH)"),
    ("LINK.F", "$(FC) $(FFLAGS) $(CPPFLAGS) $(LDFLAGS) $(TARGET_ARCH)"),
    ("FC", "f77"),
    ("LINT", "lint"),
    ("PC", "pc"),
    ("LEX.m", "$(LEX) $(LFLAGS) -t"),
    ("CPP", "$(CC) -E"),
    ("LINK.cc", "$(CXX) $(CXXFLAGS) $(CPPFLAGS) $(LDFLAGS) $(TARGET_ARCH)"),
    ("CHECKOUT,v", "+$(if $(wildcard $@),,$(CO) $(COFLAGS) $< $@)"),
    ("COMPILE.f", "$(FC) $(FFLAGS) $(TARGET_ARCH) -c"),
    ("COMPILE.r", "$(FC) $(FFLAGS) $(RFLAGS) $(TARGET_ARCH) -c"),
    ("COMPILE.S", "$(CC) $(ASFLAGS) $(CPPFLAGS) $(TARGET_MACH) -c"),
    ("GET", "get"),
    ("LINK.r", "$(FC) $(FFLAGS) $(RFLAGS) $(LDFLAGS) $(TARGET_ARCH)"),
    ("PREPROCESS.r", "$(FC) $(FFLAGS) $(RFLAGS) $(TARGET_ARCH) -F"),
    ("LINK.m", "$(OBJC) $(OBJCFLAGS) $(CPPFLAGS) $(LDFLAGS) $(TARGET_ARCH)"),
    ("LINK.p", "$(PC) $(PFLAGS) $(CPPFLAGS) $(LDFLAGS) $(TARGET_ARCH)"),
    ("YACC", "yacc"),
    ("RM", "rm -f"),
    ("WEAVE", "weave"),
    ("F77", "$(FC)"),
    ("CWEAVE", "cweave"),
    ("YACC.y", "$(YACC) $(YFLAGS)"),
    ("LINK.cpp", "$(LINK.cc)"),
    ("CO", "co"),
    ("OUTPUT_OPTION", "-o $@"),
    ("COMPILE.s", "$(AS) $(ASFLAGS) $(TARGET_MACH)"),
    ("LEX", "lex"),
    ("LINT.c", "$(LINT) $(LINTFLAGS) $(CPPFLAGS) $(TARGET_ARCH)"),
    ("COMPILE.F", "$(FC) $(FFLAGS) $(CPPFLAGS) $(TARGET_ARCH) -c"),
    ("LD", "ld"),
    ("CXX", "g++"),
    ("CC", "cc"),
    ("COMPILE.cc", "$(CXX) $(CXXFLAGS) $(CPPFLAGS) $(TARGET_ARCH) -c"),
];

/// Value of `.FEATURES`: only what this program implements (the upstream suite skips tests of missing features).
pub const FEATURES: &str = "target-specific order-only second-expansion else-if shortest-stem undefine nocomment shell-export extra-prereqs oneshell grouped-target notintermediate";

/// Built-in pattern rules as makefile text.
pub const RULES: &str = "\
%: %.o\n\
\t$(LINK.o) $^ $(LOADLIBES) $(LDLIBS) -o $@\n\
%: %.c\n\
\t$(LINK.c) $^ $(LOADLIBES) $(LDLIBS) -o $@\n\
%.ln: %.c\n\
\t$(LINT.c) -C$* $<\n\
%.o: %.c\n\
\t$(COMPILE.c) $(OUTPUT_OPTION) $<\n\
%: %.cc\n\
\t$(LINK.cc) $^ $(LOADLIBES) $(LDLIBS) -o $@\n\
%.o: %.cc\n\
\t$(COMPILE.cc) $(OUTPUT_OPTION) $<\n\
%: %.C\n\
\t$(LINK.C) $^ $(LOADLIBES) $(LDLIBS) -o $@\n\
%.o: %.C\n\
\t$(COMPILE.C) $(OUTPUT_OPTION) $<\n\
%: %.cpp\n\
\t$(LINK.cpp) $^ $(LOADLIBES) $(LDLIBS) -o $@\n\
%.o: %.cpp\n\
\t$(COMPILE.cpp) $(OUTPUT_OPTION) $<\n\
%: %.p\n\
\t$(LINK.p) $^ $(LOADLIBES) $(LDLIBS) -o $@\n\
%.o: %.p\n\
\t$(COMPILE.p) $(OUTPUT_OPTION) $<\n\
%: %.f\n\
\t$(LINK.f) $^ $(LOADLIBES) $(LDLIBS) -o $@\n\
%.o: %.f\n\
\t$(COMPILE.f) $(OUTPUT_OPTION) $<\n\
%: %.F\n\
\t$(LINK.F) $^ $(LOADLIBES) $(LDLIBS) -o $@\n\
%.o: %.F\n\
\t$(COMPILE.F) $(OUTPUT_OPTION) $<\n\
%.f: %.F\n\
\t$(PREPROCESS.F) $(OUTPUT_OPTION) $<\n\
%: %.m\n\
\t$(LINK.m) $^ $(LOADLIBES) $(LDLIBS) -o $@\n\
%.o: %.m\n\
\t$(COMPILE.m) $(OUTPUT_OPTION) $<\n\
%: %.r\n\
\t$(LINK.r) $^ $(LOADLIBES) $(LDLIBS) -o $@\n\
%.o: %.r\n\
\t$(COMPILE.r) $(OUTPUT_OPTION) $<\n\
%.f: %.r\n\
\t$(PREPROCESS.r) $(OUTPUT_OPTION) $<\n\
%.ln: %.y\n\
\t$(YACC.y) $< \n\
\t $(LINT.c) -C$* y.tab.c \n\
\t $(RM) y.tab.c\n\
%.c: %.y\n\
\t$(YACC.y) $< \n\
\t mv -f y.tab.c $@\n\
%.ln: %.l\n\
\t@$(RM) $*.c\n\
\t $(LEX.l) $< > $*.c\n\
\t$(LINT.c) -i $*.c -o $@\n\
\t $(RM) $*.c\n\
%.c: %.l\n\
\t@$(RM) $@ \n\
\t $(LEX.l) $< > $@\n\
%.r: %.l\n\
\t$(LEX.l) $< > $@ \n\
\t mv -f lex.yy.r $@\n\
%.m: %.ym\n\
\t$(YACC.m) $< \n\
\t mv -f y.tab.c $@\n\
%: %.s\n\
\t$(LINK.s) $^ $(LOADLIBES) $(LDLIBS) -o $@\n\
%.o: %.s\n\
\t$(COMPILE.s) -o $@ $<\n\
%: %.S\n\
\t$(LINK.S) $^ $(LOADLIBES) $(LDLIBS) -o $@\n\
%.o: %.S\n\
\t$(COMPILE.S) -o $@ $<\n\
%.s: %.S\n\
\t$(PREPROCESS.S) $< > $@\n\
%: %.mod\n\
\t$(COMPILE.mod) -o $@ -e $@ $^\n\
%.o: %.mod\n\
\t$(COMPILE.mod) -o $@ $<\n\
%.sym: %.def\n\
\t$(COMPILE.def) -o $@ $<\n\
%.dvi: %.tex\n\
\t$(TEX) $<\n\
%.info: %.texinfo\n\
\t$(MAKEINFO) $(MAKEINFO_FLAGS) $< -o $@\n\
%.dvi: %.texinfo\n\
\t$(TEXI2DVI) $(TEXI2DVI_FLAGS) $<\n\
%.info: %.texi\n\
\t$(MAKEINFO) $(MAKEINFO_FLAGS) $< -o $@\n\
%.dvi: %.texi\n\
\t$(TEXI2DVI) $(TEXI2DVI_FLAGS) $<\n\
%.info: %.txinfo\n\
\t$(MAKEINFO) $(MAKEINFO_FLAGS) $< -o $@\n\
%.dvi: %.txinfo\n\
\t$(TEXI2DVI) $(TEXI2DVI_FLAGS) $<\n\
%.c: %.w\n\
\t$(CTANGLE) $< - $@\n\
%.tex: %.w\n\
\t$(CWEAVE) $< - $@\n\
%.p: %.web\n\
\t$(TANGLE) $<\n\
%.tex: %.web\n\
\t$(WEAVE) $<\n\
%: %.sh\n\
\tcat $< >$@ \n\
\t chmod a+x $@\n\
%.out: %\n\
\t@rm -f $@ \n\
\t cp $< $@\n\
%.c: %.w %.ch\n\
\t$(CTANGLE) $^ $@\n\
%.tex: %.w %.ch\n\
\t$(CWEAVE) $^ $@\n\
";

/// Default suffix list (`.SUFFIXES`).
pub const SUFFIXES: &[&str] = &[
    ".out", ".a", ".ln", ".o", ".c", ".cc", ".C", ".cpp", ".p", ".f", ".F", ".m", ".r", ".y", ".l", ".ym", ".yl",
    ".s", ".S", ".mod", ".sym", ".def", ".h", ".info", ".dvi", ".tex", ".texinfo", ".texi", ".txinfo", ".w", ".ch",
    ".web", ".sh", ".elc", ".el",
];
