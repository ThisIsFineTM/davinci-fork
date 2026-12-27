//! Golden tests for the lrpar grammar. Each probe is a script run under C (`c/davinci -q -f`) and
//! under [`davinci_lrpar::run`]. `lrpar` is the value this crate produces today: a probe where
//! `lrpar` differs from C is listed in `KNOWN_DIFFERENCES`, and the tests fail if that set changes.

use davinci_lrpar::run;

struct Probe {
    name: &'static str,
    script: &'static str,
    /// Standard output of C, with the status on the last line. `None` where C's output depends on
    /// the directory it runs in (`!ls`).
    c: Option<&'static str>,
    /// Standard output of this crate, with the status on the last line.
    lrpar: &'static str,
}

/// Probes whose output differs from C. Each is explained in the module docs of `davinci_lrpar`.
const KNOWN_DIFFERENCES: &[&str] = &[
    "p02", "p04", "p06", "p08", "p12", "p20", "p21", "p22", "p24", "p26", "p27", "p28", "p30", "t1",
];

const PROBES: &[Probe] = &[
    Probe {
        name: "p01",
        script: r#"a=1 +;
b=2
print=3
"#,
        c: Some(
            r#"***      ^ parse error, line 0
2	
3	
rc=0
"#,
        ),
        lrpar: r#"***      ^ parse error, line 0
2	
3	
rc=0
"#,
    },
    Probe {
        name: "p02",
        script: r#"x=(1
+2)
y=3
"#,
        c: Some(
            r#"***     ^ parse error, line 0
*** ^ parse error, line 1
3	
rc=0
"#,
        ),
        lrpar: r#"***     ^ parse error, line 0
3	
rc=0
"#,
    },
    Probe {
        name: "p03",
        script: r#"if (1) a=1
else b=2
"#,
        c: Some(
            r#"1	
rc=0
"#,
        ),
        lrpar: r#"1	
rc=0
"#,
    },
    Probe {
        name: "p04",
        script: r#"if (1) a=1 +
else b=2
"#,
        c: Some(
            r#"***             ^ parse error, line 0
***    ^ parse error, line 1
rc=0
"#,
        ),
        lrpar: r#"***             ^ parse error, line 0
rc=0
"#,
    },
    Probe {
        name: "p05",
        script: r#"a=1
b=2 +"#,
        c: Some(
            r#"1	
rc=0
"#,
        ),
        lrpar: r#"1	
rc=0
"#,
    },
    Probe {
        name: "p06",
        script: r#"a=1 \
+ )
b=5
"#,
        c: Some(
            r#"***         ^ parse error, line 2
5	
rc=0
"#,
        ),
        lrpar: r#"***   ^ parse error, line 1
5	
rc=0
"#,
    },
    Probe {
        name: "p07",
        script: r#"if (0) a=1
"#,
        c: Some(
            r#"rc=0
"#,
        ),
        lrpar: r#"rc=0
"#,
    },
    Probe {
        name: "p08",
        script: r#"if (1) a=1
z=2
"#,
        c: Some(
            r#"1	
***  ^ parse error, line 1
rc=0
"#,
        ),
        lrpar: r#"1	
2	
rc=0
"#,
    },
    Probe {
        name: "p09",
        script: r#")1
2
"#,
        c: Some(
            r#"*** ^ parse error, line 0
2	
rc=0
"#,
        ),
        lrpar: r#"*** ^ parse error, line 0
2	
rc=0
"#,
    },
    Probe {
        name: "p10",
        script: r#"1 ; ) ; 2
"#,
        c: Some(
            r#"1	
***     ^ parse error, line 0
2	
rc=0
"#,
        ),
        lrpar: r#"1	
***     ^ parse error, line 0
2	
rc=0
"#,
    },
    Probe {
        name: "p11",
        script: r#"if (1) a=1; else b=2
"#,
        c: Some(
            r#"1	
rc=0
"#,
        ),
        lrpar: r#"1	
rc=0
"#,
    },
    Probe {
        name: "p12",
        script: r#"c=1 \
  \
  + )
"#,
        c: Some(
            r#"***               ^ parse error, line 4
rc=0
"#,
        ),
        lrpar: r#"***     ^ parse error, line 2
rc=0
"#,
    },
    Probe {
        name: "p13",
        script: r#"a=1 # hi
 b c
"#,
        c: Some(
            r#"1	
***    ^ parse error, line 1
rc=0
"#,
        ),
        lrpar: r#"1	
***    ^ parse error, line 1
rc=0
"#,
    },
    Probe {
        name: "p14",
        script: r#"a=7
if (a==7) b=1 else b=2
b
"#,
        c: Some(
            r#"7	
***                  ^ parse error, line 1
rc=0
"#,
        ),
        lrpar: r#"7	
***                  ^ parse error, line 1
rc=0
"#,
    },
    Probe {
        name: "p15",
        script: r#"x=1
)
"#,
        c: Some(
            r#"1	
*** ^ parse error, line 1
rc=0
"#,
        ),
        lrpar: r#"1	
*** ^ parse error, line 1
rc=0
"#,
    },
    Probe {
        name: "p16",
        script: r#"if (1) {a=1
"#,
        c: Some(
            r#"***            ^ parse error, line 0
rc=0
"#,
        ),
        lrpar: r#"***            ^ parse error, line 0
rc=0
"#,
    },
    Probe {
        name: "p17",
        script: r#"a=1


  x = = 2
"#,
        c: Some(
            r#"1	
***       ^ parse error, line 3
rc=0
"#,
        ),
        lrpar: r#"1	
***       ^ parse error, line 3
rc=0
"#,
    },
    Probe {
        name: "p18",
        script: r#"a=1 b=2
"#,
        c: Some(
            r#"***     ^ parse error, line 0
rc=0
"#,
        ),
        lrpar: r#"***     ^ parse error, line 0
rc=0
"#,
    },
    Probe {
        name: "p19",
        script: r#""abc
"#,
        c: Some(
            r#"*** ^ parse error, line 0
rc=0
"#,
        ),
        lrpar: r#"*** ^ parse error, line 0
rc=0
"#,
    },
    Probe {
        name: "p20",
        script: r#"a=1
!ls
b=2
"#,
        c: None,
        lrpar: r#"1	
*** ^ parse error, line 1
2	
rc=0
"#,
    },
    Probe {
        name: "p21",
        script: r#"a = 1 #c
\
\
) +
"#,
        c: Some(
            r#"1	
***     ^ parse error, line 5
rc=0
"#,
        ),
        lrpar: r#"1	
*** ^ parse error, line 3
rc=0
"#,
    },
    Probe {
        name: "p22",
        script: r#"if (1)
 a=5
else a=6
a
"#,
        c: Some(
            r#"***   ^ parse error, line 1
***    ^ parse error, line 2
4x3x2 array of float, bsq format [96 bytes]
0.000000	1.000000	2.000000	3.000000	
4.000000	5.000000	6.000000	7.000000	
8.000000	9.000000	10.00000	11.00000	

0.6474863	0.3228177	0.09562701	0.5444263	
0.6260264	0.5111974	0.02507928	0.5645081	
0.07721955	0.4223471	0.04935008	0.8962474	

rc=0
"#,
        ),
        lrpar: r#"5	
***    ^ parse error, line 2
5	
rc=0
"#,
    },
    Probe {
        name: "p23",
        script: r#"a=5 $ 3
b=2
"#,
        c: Some(
            r#"***     ^ parse error, line 0
2	
rc=0
"#,
        ),
        lrpar: r#"***     ^ parse error, line 0
2	
rc=0
"#,
    },
    Probe {
        name: "p24",
        script: r#"if (1) a=1
"#,
        c: Some(
            r#"rc=0
"#,
        ),
        lrpar: r#"1	
rc=0
"#,
    },
    Probe {
        name: "p25",
        script: r#"if (1) a=1;
"#,
        c: Some(
            r#"1	
rc=0
"#,
        ),
        lrpar: r#"1	
rc=0
"#,
    },
    Probe {
        name: "p26",
        script: r#"a = 3 /* x
y */ )
q=1
"#,
        c: Some(
            r#"***                 ^ parse error, line 1
1	
rc=0
"#,
        ),
        lrpar: r#"***      ^ parse error, line 1
1	
rc=0
"#,
    },
    Probe {
        name: "p27",
        script: r#"if (1) a=1
)
q=2
"#,
        c: Some(
            r#"1	
2	
rc=0
"#,
        ),
        lrpar: r#"1	
*** ^ parse error, line 1
2	
rc=0
"#,
    },
    Probe {
        name: "p28",
        script: r#"if (1) a=1
+ 2
q=2
"#,
        c: Some(
            r#"1	
2	
2	
rc=0
"#,
        ),
        lrpar: r#"1	
*** ^ parse error, line 1
2	
rc=0
"#,
    },
    Probe {
        name: "p29",
        script: r#"if (1) a=1

  q=2
"#,
        c: Some(
            r#"1	
2	
rc=0
"#,
        ),
        lrpar: r#"1	
2	
rc=0
"#,
    },
    Probe {
        name: "p30",
        script: r#"if (0) a=1
)
q=2
"#,
        c: Some(
            r#"2	
rc=0
"#,
        ),
        lrpar: r#"*** ^ parse error, line 1
2	
rc=0
"#,
    },
    Probe {
        name: "p31",
        script: r#"if (1) a=1
else q=3
"#,
        c: Some(
            r#"1	
rc=0
"#,
        ),
        lrpar: r#"1	
rc=0
"#,
    },
    Probe {
        name: "t1",
        script: r#"if (1) a=1
q=2
"#,
        c: Some(
            r#"1	
***  ^ parse error, line 1
rc=0
"#,
        ),
        lrpar: r#"1	
2	
rc=0
"#,
    },
];

/// Runs a probe the way the tests compare it: standard output, then the status line.
fn observed(script: &str) -> String {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let status = run(script.as_bytes(), &mut out, &mut err).expect("run");
    let mut text = String::from_utf8(out).expect("utf-8 output");
    text.push_str(&format!("rc={status}\n"));
    text
}

#[test]
fn every_probe_matches_what_the_crate_does_today() {
    for probe in PROBES {
        assert_eq!(observed(probe.script), probe.lrpar, "probe {}", probe.name);
    }
}

#[test]
fn the_differences_from_c_are_exactly_the_known_ones() {
    let differing: Vec<&str> = PROBES
        .iter()
        .filter(|p| p.c.is_none_or(|c| c != p.lrpar))
        .map(|p| p.name)
        .collect();
    assert_eq!(differing, KNOWN_DIFFERENCES);
}

#[test]
fn test_assign_passes() {
    let script = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../dv_tests/basic/test-assign"
    ))
    .expect("read test-assign");
    let mut out = Vec::new();
    let mut err = Vec::new();
    let status = run(&script, &mut out, &mut err).expect("run");
    assert_eq!(out, b"1\t\n2\t\n\"abc\"\n1\t\n2\t\n3\t\n");
    assert!(err.is_empty(), "stderr: {err:?}");
    assert_eq!(status, 0);
}
