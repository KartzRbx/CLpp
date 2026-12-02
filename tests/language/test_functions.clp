<< Each function named Test... runs on its own under `clpp-boot test`;
<< the file's top level runs first (setup shared by every test).
link @clpp.collections
link @clpp.text as Text

array<string> words = Text.split("the quick brown fox jumps over the lazy dog", " ")

void TestWordCount() {
    assertEqual(len(words), 9)
}

void TestSetRemovesRepeats() {
    Collections.Set<string> unique = {}
    for (string w in words) {
        unique.Add(w)
    }
    assertEqual(unique.Count(), 8)
    assert(unique.Has("fox"), "fox is there")
}

void TestStackOrder() {
    Collections.Stack<number> s = {}
    s.Push(1)
    s.Push(2)
    assertEqual(s.Items(), { 2, 1 })
}

void TestErrorsCanBeChecked() {
    bool failed = false
    try {
        assertEqual(1, 2)
    } catch (e) {
        failed = Text.contains(e, "expected: 2")
    }
    assert(failed, "assertEqual reports the expected value")
}

<< Not a test: needs a parameter.
void TestHelper(number n) {
    report("should not run")
}
