package flint;

import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import org.teavm.interop.Import;
import org.teavm.runtime.fs.VirtualFile;
import org.teavm.runtime.fs.VirtualFileAccessor;
import org.teavm.runtime.fs.VirtualFileSystem;

/** What {@code java.io.File} and its streams reach: the plugin's folder on the server, which is all of the disk that it sees. */
final class Disk implements VirtualFileSystem {
    private static final int CREATE = 1, EXCLUSIVE = 4;
    private static final int READ = 1, WRITE = 2;
    private static final int DIRECTORY = 3, FILE = 6;
    /** (The server reads no more at once.) */
    private static final int PIECE = 1 << 16;
    private static int folder = -1;

    @Override
    public String getUserDir() {
        return "/";
    }

    @Override
    public VirtualFile getFile(String path) {
        return new Entry(path);
    }

    @Override
    public boolean isWindows() {
        return false;
    }

    @Override
    public String[] getRoots() {
        return new String[] {"/"};
    }

    @Override
    public String canonicalize(String path) {
        List<String> parts = new ArrayList<>();
        for (String part : path.split("/")) {
            if (part.equals("..")) {
                if (!parts.isEmpty()) parts.remove(parts.size() - 1);
            } else if (!part.isEmpty() && !part.equals(".")) {
                parts.add(part);
            }
        }
        return "/" + String.join("/", parts);
    }

    private static int folder() {
        if (folder < 0) {
            long mark = Memory.mark();
            int back = Memory.alloc(8, 4);
            Wasi.folders(back);
            if (Memory.i32(back + 4) > 0) folder = Memory.i32(Memory.i32(back));
            Memory.release(mark);
        }
        return folder;
    }

    private final class Entry implements VirtualFile {
        private final String path;

        Entry(String path) {
            // (Seen from the folder, which is `.` itself.)
            String whole = canonicalize(path);
            this.path = whole.equals("/") ? "." : whole.substring(1);
        }

        private String inside(String name) {
            return path.equals(".") ? name : path + "/" + name;
        }

        @Override
        public String getName() {
            return path.equals(".") ? "" : path.substring(path.lastIndexOf('/') + 1);
        }

        /** One of the numbers that are known about it; -1 if it is not there. */
        private long about(int at, boolean whole) {
            long mark = Memory.mark();
            int back = Memory.alloc(104, 8), name = Memory.place(path);
            Wasi.stat(folder(), 1, name, Memory.length, back);
            long number = Memory.u8(back) != 0 ? -1 : whole ? Memory.i64(back + at) : Memory.u8(back + at);
            Memory.release(mark);
            return number;
        }

        @Override
        public boolean isDirectory() {
            return about(8, false) == DIRECTORY;
        }

        @Override
        public boolean isFile() {
            return about(8, false) == FILE;
        }

        @Override
        public boolean exists() {
            return about(8, false) >= 0;
        }

        @Override
        public int length() {
            return (int) Math.max(Math.min(about(24, true), Integer.MAX_VALUE), 0);
        }

        @Override
        public long lastModified() {
            return Math.max(about(64, true), 0) * 1000;
        }

        @Override
        public boolean canRead() {
            return exists();
        }

        @Override
        public boolean canWrite() {
            return exists();
        }

        @Override
        public boolean setLastModified(long time) {
            return false;
        }

        @Override
        public boolean setReadOnly(boolean readOnly) {
            return false;
        }

        @Override
        public String[] listFiles() {
            int from = open(path, 0, READ);
            if (from < 0) return null;
            long mark = Memory.mark();
            try {
                int back = Memory.alloc(20, 4);
                Wasi.list(from, back);
                if (Memory.u8(back) != 0) return null;
                int stream = Memory.i32(back + 4);
                List<String> names = new ArrayList<>();
                while (true) {
                    long before = Memory.mark();
                    Wasi.next(stream, back);
                    if (Memory.u8(back) != 0 || Memory.u8(back + 4) == 0) break;
                    names.add(Memory.string(back + 12));
                    Memory.release(before);
                }
                Wasi.dropList(stream);
                return names.toArray(new String[0]);
            } finally {
                Memory.release(mark);
                Wasi.drop(from);
            }
        }

        @Override
        public VirtualFileAccessor createAccessor(boolean readable, boolean writable, boolean append) {
            int file = open(path, writable ? CREATE : 0, (readable ? READ : 0) | (writable ? WRITE : 0));
            return file < 0 ? null : new Opened(file, append);
        }

        @Override
        public boolean createFile(String name) throws IOException {
            String file = inside(name);
            if (new Entry(file).exists()) return false;
            int made = open(file, CREATE | EXCLUSIVE, WRITE);
            if (made < 0) throw new IOException(file + " cannot be made");
            Wasi.drop(made);
            return true;
        }

        @Override
        public boolean createDirectory(String name) {
            return done((path, length, back) -> Wasi.createDirectory(folder(), path, length, back), inside(name));
        }

        @Override
        public boolean delete() {
            return isDirectory() ? done((path, length, back) -> Wasi.removeDirectory(folder(), path, length, back), path)
                : done((path, length, back) -> Wasi.removeFile(folder(), path, length, back), path);
        }

        @Override
        public boolean adopt(VirtualFile file, String name) {
            long mark = Memory.mark();
            int from = Memory.place(((Entry) file).path), length = Memory.length;
            boolean done = done((path, long1, back) -> Wasi.rename(folder(), from, length, folder(), path, long1, back), inside(name));
            Memory.release(mark);
            return done;
        }
    }

    private interface Doing {
        void run(int path, int length, int back);
    }

    /** Something that is done with a path, and has no other answer than whether it worked. */
    private static boolean done(Doing what, String path) {
        long mark = Memory.mark();
        int back = Memory.alloc(2, 1), at = Memory.place(path);
        what.run(at, Memory.length, back);
        boolean done = Memory.u8(back) == 0;
        Memory.release(mark);
        return done;
    }

    /** -1: it cannot be opened. */
    private static int open(String path, int how, int why) {
        long mark = Memory.mark();
        int back = Memory.alloc(8, 4), at = Memory.place(path);
        Wasi.open(folder(), 1, at, Memory.length, how, why, back);
        int file = Memory.u8(back) == 0 ? Memory.i32(back + 4) : -1;
        Memory.release(mark);
        return file;
    }

    private static final class Opened implements VirtualFileAccessor {
        private int file;
        private int at;

        Opened(int file, boolean append) {
            this.file = file;
            if (append) at = size();
        }

        @Override
        public int read(byte[] buffer, int offset, int limit) throws IOException {
            long mark = Memory.mark();
            try {
                int back = Memory.alloc(16, 4);
                Wasi.read(file, Math.min(limit, PIECE), at, back);
                if (Memory.u8(back) != 0) throw new IOException("the file cannot be read");
                int from = Memory.i32(back + 4), length = Memory.i32(back + 8);
                Memory.copy(from, buffer, offset, length);
                at += length;
                return length;
            } finally {
                Memory.release(mark);
            }
        }

        @Override
        public void write(byte[] buffer, int offset, int limit) throws IOException {
            while (limit > 0) {
                long mark = Memory.mark();
                try {
                    int length = Math.min(limit, PIECE), back = Memory.alloc(16, 8), from = Memory.alloc(length, 1);
                    Memory.copy(buffer, offset, from, length);
                    Wasi.write(file, from, length, at, back);
                    int written = Memory.u8(back) != 0 ? 0 : (int) Memory.i64(back + 8);
                    if (written <= 0) throw new IOException("the file cannot be written");
                    at += written;
                    offset += written;
                    limit -= written;
                } finally {
                    Memory.release(mark);
                }
            }
        }

        @Override
        public int tell() {
            return at;
        }

        @Override
        public void seek(int target) {
            at = target;
        }

        @Override
        public void skip(int amount) {
            at += amount;
        }

        @Override
        public int size() {
            long mark = Memory.mark();
            int back = Memory.alloc(104, 8);
            Wasi.about(file, back);
            int size = Memory.u8(back) != 0 ? 0 : (int) Memory.i64(back + 24);
            Memory.release(mark);
            return size;
        }

        @Override
        public void resize(int size) throws IOException {
            long mark = Memory.mark();
            int back = Memory.alloc(2, 1);
            Wasi.resize(file, size, back);
            boolean wrong = Memory.u8(back) != 0;
            Memory.release(mark);
            if (wrong) throw new IOException("the file cannot be made " + size + " bytes long");
        }

        @Override
        public void close() {
            if (file >= 0) Wasi.drop(file);
            file = -1;
        }

        @Override
        public void flush() {}
    }

    /** The files of WASI, the system interface of WebAssembly. */
    private static final class Wasi {
        private static final String TYPES = "wasi:filesystem/types@0.2.0", THEIR = "[method]descriptor.";

        @Import(module = "wasi:filesystem/preopens@0.2.0", name = "get-directories")
        static native void folders(int back);

        @Import(module = TYPES, name = THEIR + "open-at")
        static native void open(int in, int links, int path, int length, int how, int why, int back);

        @Import(module = TYPES, name = "[resource-drop]descriptor")
        static native void drop(int file);

        @Import(module = TYPES, name = THEIR + "read")
        static native void read(int file, long length, long from, int back);

        @Import(module = TYPES, name = THEIR + "write")
        static native void write(int file, int bytes, int length, long to, int back);

        @Import(module = TYPES, name = THEIR + "set-size")
        static native void resize(int file, long size, int back);

        @Import(module = TYPES, name = THEIR + "stat")
        static native void about(int file, int back);

        @Import(module = TYPES, name = THEIR + "stat-at")
        static native void stat(int in, int links, int path, int length, int back);

        @Import(module = TYPES, name = THEIR + "read-directory")
        static native void list(int folder, int back);

        @Import(module = TYPES, name = "[method]directory-entry-stream.read-directory-entry")
        static native void next(int list, int back);

        @Import(module = TYPES, name = "[resource-drop]directory-entry-stream")
        static native void dropList(int list);

        @Import(module = TYPES, name = THEIR + "create-directory-at")
        static native void createDirectory(int in, int path, int length, int back);

        @Import(module = TYPES, name = THEIR + "remove-directory-at")
        static native void removeDirectory(int in, int path, int length, int back);

        @Import(module = TYPES, name = THEIR + "unlink-file-at")
        static native void removeFile(int in, int path, int length, int back);

        @Import(module = TYPES, name = THEIR + "rename-at")
        static native void rename(int in, int path, int length, int to, int newPath, int newLength, int back);
    }
}
