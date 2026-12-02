<< @clpp.collections: Set, Queue, Stack and SortedMap (std/collections.clp).
link @clpp.collections

def Tags = string

<< Set: no repeats, first-added order.
Collections.Set<Tags> tags = {}
post(tags.Add("fire"))
post(tags.Add("ice"))
post(tags.Add("fire"))
post(tags.Count())
post(tags.Has("ice") .: " " .: tags.Has("rock"))
for (string t in tags) {
    post("tag " .: t)
}
Collections.Set<Tags> other = {}
other.Add("ice")
other.Add("wind")
post(len(tags.Union(other).Items()) .: " in the union")
for (string t in tags.Intersect(other)) {
    post("both: " .: t)
}
for (string t in tags.Difference(other)) {
    post("only here: " .: t)
}
post(tags.Remove("fire") .: " " .: tags.Remove("fire"))
post(tags.Count())
tags.Clear()
post(tags.IsEmpty())

<< Numbers work as set values too.
Collections.Set<number> visited = {}
for (number n in { 3, 1, 3, 2, 1 }) {
    visited.Add(n)
}
post(visited.Items())

<< Queue: first in, first out (stays fast over many pops).
Collections.Queue<string> line = {}
line.Push("ana")
line.Push("bia")
line.Push("caio")
post(line.Peek() .: " is first, " .: line.Count() .: " waiting")
post(line.Pop())
post(line.Items())
Collections.Queue<number> big = {}
for (number i in 0 .. 100) {
    big.Push(i)
}
number sum = 0
number pops = 0
while (big.Count() > 10) {
    sum += big.Pop()
    pops += 1
}
post(pops .: " pops, sum " .: sum .: ", next " .: big.Peek())
try {
    Collections.Queue<number> empty = {}
    empty.Pop()
} catch (e) {
    post("caught: " .: e)
}

<< Stack: last in, first out; Items goes top to bottom.
Collections.Stack<string> undo = {}
undo.Push("type a")
undo.Push("type b")
undo.Push("delete")
post(undo.Items())
post(undo.Pop() .: ", then " .: undo.Peek())
post(undo.Count())

<< Matching brackets with a stack.
bool Balanced(string text) {
    Collections.Stack<string> open = {}
    for (string c in text) {
        if (c == "(" or c == "[") {
            open.Push(c)
        } else if (c == ")" or c == "]") {
            if (open.IsEmpty()) {
                return false
            }
            string last = open.Pop()
            if ((c == ")" and last != "(") or (c == "]" and last != "[")) {
                return false
            }
        }
    }
    return open.IsEmpty()
}
post(Balanced("(a[b]c)") .: " " .: Balanced("(a]") .: " " .: Balanced("(("))

<< SortedMap: keys stay sorted.
Collections.SortedMap<string, number> prices = {}
prices.Set("pear", 3)
prices.Set("apple", 1)
prices.Set("fig", 7)
prices.Set("apple", 2)
for (string fruit in prices) {
    post(fruit .: " costs " .: prices.Get(fruit))
}
post(prices.ValuesInOrder())
post(prices.First() .: " .. " .: prices.Last())
post(prices.GetOr("kiwi", 0))
post(prices.Remove("fig") .: " " .: prices.Has("fig") .: " " .: prices.Count())
Collections.SortedMap<number, string> ranks = {}
for (number score in { 50, 10, 90, 30 }) {
    ranks.Set(score, "p" .: score)
}
post(ranks.Keys())
try {
    prices.Get("kiwi")
} catch (e) {
    post("caught: " .: e)
}

<< A collection as a field.
def Level {
    string Name
    Collections.Set<string> Enemies
}
Level level = Level { Name = "cave", Enemies = {} }
level.Enemies.Add("bat")
level.Enemies.Add("bat")
level.Enemies.Add("slime")
post(level.Name .: ": " .: level.Enemies.Count() .: " kinds")
