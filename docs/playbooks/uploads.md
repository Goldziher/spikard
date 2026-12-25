# File Uploads

Handle multipart uploads with consistent patterns per binding.

## Upload handler

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Validation

Always validate uploaded files to prevent security issues and resource exhaustion:

**File size limits**: Prevent denial-of-service attacks by enforcing maximum file sizes before processing.

**MIME type validation**: Check the `content_type` field to ensure only expected file types are accepted. Never trust file extensions alone.

**Filename sanitization**: Use `path.basename()` or equivalent to prevent directory traversal attacks. Malicious filenames like `../../etc/passwd` could overwrite system files.

**Content validation**: For images, consider using libraries to validate that the file content matches the declared MIME type.

## Storage strategies

### Local filesystem

Store files on the server's filesystem for simple deployments:

- Generate unique filenames using UUIDs to prevent collisions
- Create organized directory structures (e.g., by date or user ID)
- Set appropriate file permissions
- Consider disk space monitoring

### Cloud storage (S3, GCS, Azure Blob)

For production deployments, use object storage:

- Direct uploads reduce server load
- Built-in redundancy and scalability
- CDN integration for faster downloads
- Lifecycle policies for automatic cleanup

### Database storage

Store small files (< 1MB) directly in databases:

- Simplifies backup and replication
- Keeps data and metadata together
- Not recommended for large files due to performance impact

## Testing file uploads

Cover these cases: a valid file, a file above the size limit, a content type you do not accept, and a
filename that contains `../`.

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Security considerations

- **Virus scanning**: For user-generated content, integrate antivirus scanning before storage
- **Content-Type spoofing**: Validate file signatures (magic bytes) in addition to MIME types
- **Resource limits**: Set timeouts for upload processing to prevent slowloris attacks
- **Access control**: Verify user permissions before allowing uploads
- **Temporary file cleanup**: Ensure temporary files are deleted after processing or on errors

## Tips

- Enforce size/type limits via middleware or schema where supported.
- For large uploads, stream chunks instead of reading all bytes into memory.
- Return metadata (filename, size, type) and store bytes in durable storage.
- Use presigned URLs for direct client-to-S3 uploads to bypass your server entirely.
- Implement rate limiting to prevent abuse of upload endpoints.
