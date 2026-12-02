<< @clpp.collections: Set, Queue, Stack and SortedMap, written in CL++.
<< link @clpp.collections   then   Collections.Set<string> seen = {}
<< Every collection has Items(), so `for (T x in collection)` works.

<< Values without repeats, kept in the order they were first added.
export def Set<T> {
    dictionary<T, bool> Values

    << Adds the value; true when it was not there yet.
    bool Add(T value) {
        if (find(@Values, value)) {
            return false
        }
        @Values[value] = true
        return true
    }

    bool Has(T value) {
        return find(@Values, value)
    }

    << Removes the value; true when it was there.
    bool Remove(T value) {
        if (not find(@Values, value)) {
            return false
        }
        remove(@Values, value)
        return true
    }

    number Count() {
        return len(@Values)
    }

    bool IsEmpty() {
        return len(@Values) == 0
    }

    void Clear() {
        @Values = {}
    }

    array<T> Items() {
        array<T> out = {}
        for (T value in @Values) {
            push(out, value)
        }
        return out
    }

    << Values in this set and in the other one.
    Set<T> Union(Set<T> other) {
        Set<T> out = {}
        for (T value in @Values) {
            out.Add(value)
        }
        for (T value in other.Values) {
            out.Add(value)
        }
        return out
    }

    << Values in both sets.
    Set<T> Intersect(Set<T> other) {
        Set<T> out = {}
        for (T value in @Values) {
            if (other.Has(value)) {
                out.Add(value)
            }
        }
        return out
    }

    << Values in this set but not in the other one.
    Set<T> Difference(Set<T> other) {
        Set<T> out = {}
        for (T value in @Values) {
            if (not other.Has(value)) {
                out.Add(value)
            }
        }
        return out
    }
}

<< First in, first out. Push adds at the back, Pop takes from the front.
export def Queue<T> {
    array<T> Values
    number Head

    void Push(T value) {
        push(@Values, value)
    }

    << Takes the value at the front; an error when the queue is empty.
    T Pop() {
        if (@Head >= len(@Values)) {
            report("Queue.Pop: the queue is empty")
        }
        T value = @Values[@Head]
        @Head += 1
        << Drop the used part now and then, so Pop stays fast.
        if (@Head > 32 and @Head * 2 > len(@Values)) {
            @Values = @Values[@Head .. len(@Values)]
            @Head = 0
        }
        return value
    }

    << The value at the front, without taking it.
    T Peek() {
        if (@Head >= len(@Values)) {
            report("Queue.Peek: the queue is empty")
        }
        return @Values[@Head]
    }

    number Count() {
        return len(@Values) - @Head
    }

    bool IsEmpty() {
        return @Head >= len(@Values)
    }

    void Clear() {
        @Values = {}
        @Head = 0
    }

    << Front to back.
    array<T> Items() {
        return @Values[@Head .. len(@Values)]
    }
}

<< Last in, first out. Push and Pop work at the top.
export def Stack<T> {
    array<T> Values

    void Push(T value) {
        push(@Values, value)
    }

    << Takes the value at the top; an error when the stack is empty.
    T Pop() {
        if (len(@Values) == 0) {
            report("Stack.Pop: the stack is empty")
        }
        return pop(@Values)
    }

    << The value at the top, without taking it.
    T Peek() {
        if (len(@Values) == 0) {
            report("Stack.Peek: the stack is empty")
        }
        return @Values[len(@Values) - 1]
    }

    number Count() {
        return len(@Values)
    }

    bool IsEmpty() {
        return len(@Values) == 0
    }

    void Clear() {
        @Values = {}
    }

    << Top to bottom: the order Pop would give them.
    array<T> Items() {
        array<T> out = {}
        number i = len(@Values) - 1
        while (i >= 0) {
            push(out, @Values[i])
            i -= 1
        }
        return out
    }
}

<< A dictionary whose keys stay sorted (numbers or strings).
export def SortedMap<K, V> {
    array<K> Order
    dictionary<K, V> Values

    << Where the key is, or where it would go.
    number Position(K key) {
        number low = 0
        number high = len(@Order)
        while (low < high) {
            number middle = (low + high) / 2
            if (@Order[middle] < key) {
                low = middle + 1
            } else {
                high = middle
            }
        }
        return low
    }

    void Set(K key, V value) {
        if (not find(@Values, key)) {
            insert(@Order, @Position(key), key)
        }
        @Values[key] = value
    }

    << The value of a key; an error when the key is missing.
    V Get(K key) {
        if (not find(@Values, key)) {
            report(`SortedMap.Get: no key ${key}`)
        }
        return @Values[key]
    }

    << The value of a key, or the fallback when it is missing.
    V GetOr(K key, V fallback) {
        if (find(@Values, key)) {
            return @Values[key]
        }
        return fallback
    }

    bool Has(K key) {
        return find(@Values, key)
    }

    << Removes the key; true when it was there.
    bool Remove(K key) {
        if (not find(@Values, key)) {
            return false
        }
        remove(@Order, @Position(key))
        remove(@Values, key)
        return true
    }

    number Count() {
        return len(@Order)
    }

    bool IsEmpty() {
        return len(@Order) == 0
    }

    << The smallest key; an error when the map is empty.
    K First() {
        if (len(@Order) == 0) {
            report("SortedMap.First: the map is empty")
        }
        return @Order[0]
    }

    << The largest key; an error when the map is empty.
    K Last() {
        if (len(@Order) == 0) {
            report("SortedMap.Last: the map is empty")
        }
        return @Order[len(@Order) - 1]
    }

    << The keys, smallest first.
    array<K> Keys() {
        return @Order[0 .. len(@Order)]
    }

    << The values, in the order of their keys.
    array<V> ValuesInOrder() {
        array<V> out = {}
        for (K key in @Order) {
            push(out, @Values[key])
        }
        return out
    }

    << Keys smallest first, like looping over a dictionary gives its keys.
    array<K> Items() {
        return @Keys()
    }
}
