import java.util.ArrayList;
import java.util.List;

/**
 * Fixture source for the generic class declaration golden test.
 * Compile me: javac GenericShapes.java  (kept alongside the .class)
 */
public class GenericShapes<T extends Number & Comparable<T>, R> extends ArrayList<T> implements List<T> {

    private T first;
    private List<R> rest = new ArrayList<>();

    public GenericShapes(T first) {
        this.first = first;
    }

    public <U> U fold(U initial, java.util.function.BiFunction<U, T, U> f) {
        U acc = initial;
        for (T item : this) {
            acc = f.apply(acc, item);
        }
        return acc;
    }

    public T getFirst() {
        return first;
    }

    public List<R> getRest() {
        return rest;
    }
}
